# Rust Port Testing Policy

**Status:** Mandatory. Every change that ports C/C++ code to Rust MUST follow
this policy exactly. If a rule cannot be followed for a specific unit, stop and
record the exception on the tracking issue under **Decisions:** (the format
[coordination.md](coordination.md) §2 uses) before writing code; do not
silently deviate.

## Goal

OBS Studio keeps its **existing public API**, but its internals are rewritten
in Rust. Concretely, the following stay compatible:

- The **libobs C API and ABI**: every `EXPORT` function signature, every public
  struct layout, and every public header under `libobs/`. Existing plugins and
  the frontend must compile against the unchanged headers and work unmodified.
- The **obs-websocket v5 protocol**, byte-for-byte on the wire.
- The frontend API (`obs-frontend-api`), scripting bindings, and the
  `window.obsstudio` browser-source API.

### Public and internal boundaries

Public headers, exported symbols, opaque-handle behavior, and public struct
layouts are compatibility contracts. `obs-internal.h` is a private header,
not a public ABI contract: its layouts may change when the C users of a field
have been ported or moved behind an internal accessor. Inventory those users
before changing a field. Adapt remaining C callers in a separate,
behavior-neutral commit or PR, with the existing C tests still passing;
then port the isolated unit. Do not edit a public header or an existing C test
to accommodate the Rust implementation. The one exception is a test of private
code: see
[Retiring C tests of private code](#retiring-c-tests-of-private-code).

This distinction matters for Phase 6. Core files share `obs-internal.h` by
direct field access, while `obs-data.h` exposes opaque handles whose layouts
live only in `obs-data.c`. The first core seam is `obs-data.c`, after its C
behavior has been characterized. Large files enter through the function
extraction workflow below: extract a C unit verbatim and land that change
before replacing the extracted file with Rust. The four tiers still apply to
each resulting unit, including symbol parity and differential tests.

Tests exist to prove two separate things: that the Rust code is correct, and
that it is a drop-in replacement for the C code it replaces. One kind of test
cannot prove both, so every ported unit carries the four tiers below.

## The four tiers

### Tier 1 — Rust unit tests (correctness of the Rust core)

- Written in Rust with `#[test]`, against the **safe Rust API** (no `unsafe`,
  no FFI types).
- Every assertion in the existing C test for that unit (if any) is ported 1:1
  into Rust, in a test whose name references the C test it mirrors.
- New edge cases are added here.
- Run with `soldr cargo test`.

### Tier 2 — Existing C tests against the Rust implementation (API/ABI compatibility)

- The existing C tests (`test/cmocka/*.c`, and any other C/C++ test for the
  unit) are **kept and never rewritten or edited** to accommodate the port.
  They are the compatibility check. Cases that test private code can be
  retired, never edited to pass: see
  [Retiring C tests of private code](#retiring-c-tests-of-private-code).
- The Rust crate exports the original C symbols through a thin
  `#[no_mangle] pub extern "C"` shim with `#[repr(C)]` structs. The shim only
  converts types and delegates to the safe core; it contains no logic.
- The **existing public C header is the source of truth** for the public ABI.
  Do not generate a replacement header or edit the public header as part of a
  port.
  Public struct layouts MUST match the C layout exactly, including any
  awkward field types (e.g. `uint8_t pos` stays `u8` at the C boundary even if
  the safe core uses `usize`).
- A layout test MUST assert `size_of`, `align_of`, and every field offset of
  each `#[repr(C)]` struct against values measured from the real C header
  (via the oracle crate, see Tier 3).
- The normal application builds, links and installs **hybrid `libobs`**: the
  completed Rust implementations plus unported C/C++. Replaced C sources are
  excluded from this target. Rust is required; a missing toolchain is an error.
- Compatibility validation explicitly enables `OBS_BUILD_C_REFERENCE=ON` and
  builds `libobs-c-reference` as well. It is excluded from the default build,
  never installed, and shares the unported object library with production.
  Both binaries retain identical public symbols, file names and ABI versions.
  The unchanged tests pass against **both**: mode `OFF` loads the C reference,
  mode `ON` loads production hybrid `libobs`. These mode names belong to the
  test harness; branding does not select the implementation.
- Each port moves its C file's `#include` into a ported unity group
  (`libobs/build/libobs.ported-*+.h.c`), selected by the canonical
  `libobs/build/source-sets.d/`, or registered in the port's own
  `libobs/build/ported-source-sets/<unit>.json` with any per-group compile
  options and headers (BUILD.md, #3236), so the port edits no shared CMake
  file. The reference keeps compiling that group;
  production links the Rust replacement. Keep C reference/oracle sources during
  migration; their exclusion from production does not end parity coverage.
- Hybrid `libobs` MUST export exactly the C reference's dynamic symbols:
  no missing C symbols or leaked Rust internals. Keep platform export controls.
- Run `rust/tools/linux-validate/run.py` to check both requirements. It builds
  once in Docker, runs the cmocka tests against each libobs, and diffs the
  exported symbols. PR CI's Tier 2 jobs run it and satisfy this requirement;
  paste its summary into the PR only if you ran it locally.
- Tests for the C boundary are written in C (they already are). Do not add
  C++ tests for C APIs.
- Memory that C code later frees or resizes (e.g. darray buffers) MUST be
  allocated with libobs `bmalloc`/`bfree`, declared once in
  `rust/obs-util/src/ffi/darray.rs`.
- `bmalloc`/`bfree` are now the Rust bmem port
  (`rust/obs-util/src/ffi/bmem.rs`, re-exported from `ffi/darray.rs`). Under
  `cargo test`, the base/platform symbols they and the oracles need come from
  the oracle crate (`oracle/test_stubs.c`, `oracle/file_serializer_host.c`,
  `oracle/platform_conv_host.c` and the real `util/base-variadic.c`), linked
  by every obs-util test via `use obs_c_oracle as _;`. Oracle copies of C
  that is now ported (e.g. `util/utf8.c`) are compiled under `oracle_*` names
  so they never clash with the Rust shims.
- C ABI shims for symbols libobs does not export (base.c internals, utf8) are
  listed in their FFI module's own fragment,
  `libobs/cmake/rust-hidden.d/<crate>-<ffi module>.txt`, instead of
  `rust-exports.d/`. `libobs/cmake/rust-hidden.cmake` (and `rust/obs-build`)
  generates the ELF version script (`local:`) and the macOS unexports list
  from the fragments and `rust-hidden-base.txt` at configure time; neither is
  committed, so ports never edit a shared list (#3233), and a fragment-only
  change runs CI on Linux only. `export_list.rs` checks that every shim is
  exported or hidden and that each fragment names only its module's shims.
- Windows: Rust `#[no_mangle]` symbols are not dllexport, so every C ABI shim
  symbol is listed in `libobs/cmake/rust-exports.d/<crate>-<ffi module>.txt`
  (one fragment per FFI module, so ports don't edit a shared list), which
  `libobs/cmake/rust.cmake` turns into `/EXPORT:` linker options.
  `rust/obs-util/tests/platform/export_list.rs` fails if a fragment and the
  `#[unsafe(no_mangle)]` functions in its `rust/<crate>/src/ffi/<module>.rs`
  differ.
- macOS: the generated `rust-unexports-macos.txt` hides Rust internals with
  `-unexported_symbols_list`.
- CI: `.github/workflows/build-project.yaml` runs the Rust tests on Linux,
  macOS and Windows (job `rust-tests`). It runs
  `rust/tools/linux-validate/run.py` (job `rust-linux-tier2`) and
  `rust/tools/tier2-validate/validate.sh` / `validate.ps1` on macOS and
  Windows (job `rust-tier2`). Each OFF/ON pair must export identical symbol
  sets. Every new lane compiles on Linux with soldr, and macOS and Windows only
  run the result ([Build hosts](../ci-tooling.md#build-hosts)). The lanes that
  still compile on those machines are to be removed (#7127, #7846).

### Tier 3 — Differential tests against the original C (behavioral parity)

- The original C source is compiled into the Rust test build as an **oracle**
  through the `rust/obs-c-oracle` crate (a dev-dependency only, built with
  the `cc` crate). Oracle symbols are renamed with an `oracle_` prefix by a
  wrapper `.c` file that `#define`s each exported name and then `#include`s
  the original source file. The original file is not copied or modified.
- When the C ABI forces a behavior the safe API should not have (e.g. a
  `uint8_t` position that wraps), make the core generic over it rather than
  duplicating logic in the shim; see `Position` in
  `rust/obs-util/src/bitstream.rs`.
- A `proptest` test feeds random inputs to both the oracle and the Rust shim
  and asserts identical outputs and identical observable state.
- A mutation check is expected once per port: temporarily break the core and
  confirm the differential test fails, and say so in the PR.
- Known, intentional differences from the C behavior (bug fixes) MUST be
  listed in the test file and in the tracking issue, and the property test
  must exclude exactly those inputs, no more.
- When a C source is removed from the production tree, move that original
  source to `rust/obs-c-oracle/legacy/` (created by the first such removal;
  it is the one allowed copy of ported C) in the same change and update its
  oracle wrapper. Keep Tier 3 parity running; the production source's
  deletion does not end the behavioral baseline. See
  [release-criteria.md](release-criteria.md) for the release and rollback
  gates before removing a C implementation.

### Tier 4 — Black-box protocol tests (external network API)

- Applies to obs-websocket and any other network-facing surface.
- Written against the running server over the wire, independent of the
  implementation language. The suite MUST pass against the unchanged C++
  obs-websocket plugin loaded by both libobs builds (the C reference and
  hybrid). The plugin is never ported (AGENTS.md).

## Required workflow for each ported unit

1. **RED:** commit the Tier 1 port of the existing test (and new edge cases)
   against stub implementations (`todo!()`), and show `soldr cargo test`
   failing.
2. **GREEN:** implement the safe Rust core until Tier 1 passes.
3. Add the C shim, the layout test, and the Tier 3 differential test.
4. Move the C file's `#include` into a ported group (`libobs/build/libobs.ported-*+.h.c`,
   [BUILD.md](../../BUILD.md)) and run `rust/tools/linux-validate/run.py`: the unchanged C tests pass against
   `libobs-c-reference` and hybrid `libobs`, and the exported symbol sets are identical.
5. Record every intentional behavior difference in the tracking issue.

A port is not done until all applicable tiers pass. "Tier 1 passes" alone is
not done.

`CI Gate ✅` on `obs-rust/obs-studio` decides admission. Complete client evidence
from a verified org-member PR author and final HEAD signer can replace selected
PR checks under immutable-base policy; it is self-reported, not execution proof.
The merge queue always executes the selected heavy tiers on the combined result.
Missing/untrusted/partial/invalid proofs, forks and verifier/API errors retain real
selected PR checks, including clippy/Dylint on all six supported targets. Client
tooling is optional and strict refusal is opt-in; sign only after stamping.
Open a PR (a draft is fine) once the RED commit exists and let CI run the
tiers; running them locally first (`./lint`, `./unittest`, `local-gate run`)
is recommended, not required. The tiers, RED then GREEN, and the ban on
editing C tests or public headers stay mandatory.

## Extracting a function before porting it

If the unit to port is one function inside a larger C file,
Hybrid `libobs` cannot drop it, because the ported lists hold whole files.

1. First move the function verbatim into its own `.c` file in the same
   directory.
2. Use a separate, behavior-neutral commit/PR that contains no Rust and changes
   no signature, header, or behavior.
3. Add the new file to a libobs unity group (`libobs/build/`, [BUILD.md](../../BUILD.md)).
4. The unchanged C tests must pass.
5. Only then port the new file with the normal workflow, and move its
   `#include` into a ported group.

Example: `os_get_path_extension` moves from `util/platform.c` to
`util/path-extension.c`.

## Characterization tests for units without C tests

If the C unit to port has no existing C test, Tier 2 has nothing to run. First
add a cmocka characterization test `test/cmocka/test_<unit>.c` that pins the
CURRENT C behavior, including odd or buggy behavior. Comment such cases as
"characterized, not endorsed".

- It lands in its own commit/PR BEFORE the port, contains no Rust, and passes
  against the C reference and hybrid `libobs` (nothing is swapped yet).
- From then on it is an existing C test under Tier 2: the port may not edit
  it. Tier 1 ports its assertions 1:1 into Rust.
- Register it in `test/cmocka/CMakeLists.txt` and add it to the `cmocka-tests`
  aggregate target like the others.
- If the C source is not exported from libobs (e.g. `util/utf8.c`), compile
  that C source into the test executable, as `test_formatted_filename` does.
  The test must then be marked as characterizing the C source only: it cannot
  exercise the Rust swap until the symbol is reachable.
- Use only portable behavior, or guard platform-specific cases with
  `#ifdef _WIN32` / `#ifndef _WIN32`.
- Don't call `fail_msg()` in a test that Windows builds: it expands to
  cmocka's private `cm_print_error()`, which the Windows cmocka does not
  export, so the test fails to link (LNK2019, #1580, #1713). Print the
  diagnostic with `fprintf(stderr, ...)` and then call `fail()`.
  `ci/test_cmocka_windows_diagnostics.py` (Fast Gate) catches the call; it
  is a source check for this one symbol, not proof that the test links on
  Windows (#1739).
- A PR's green checks prove only the lanes its paths selected. A shared
  `.c` test selects Linux Tier 2, not Windows or macOS, so don't claim a new
  test builds everywhere unless a native Tier 2 run built it.

### Port order for Phase 3 (pure leaf utilities)

1. `crc32`
2. `utf8`
3. `lexer.c` / `cf-lexer.c` / `cf-parser.c`
4. `text-lookup.c`
5. `dstr.c`
6. `base.c` (done: the variadic `blog`/`blogva`/`bcrash` stay in
   `util/base-variadic.c`)
7. `bmem.c` last: a wrong allocator breaks every other Tier 2 run.

- The `utf8` and `dstr` Tier 3 parity tests MUST generate arbitrary byte
  strings, including invalid UTF-8.
- The `bmem` port MUST match the 32-byte alignment, the
  `bmalloc`/`brealloc`/`bfree` hooks, and `bnum_allocs` accounting:
  `brealloc(NULL, n)` counts as an allocation, and `bfree(NULL)` does not
  decrement.

### Port order and rules for Phase 4 (stateful, I/O and platform utilities)

The characterization tests `test_file_serializer`, `test_config_file`,
`test_threading`, `test_task`, `test_pipe`, `test_profiler` and
`test_platform` land first (the first Phase 4 PR) and are thereafter unchanged
Tier 2 checks.

1. `file-serializer.c` and `buffered-file-serializer.c`
2. `config-file.c`
3. `task.c`
4. `profiler.c` (`source-profiler.c` is Phase 6 core work because it accesses
   `obs-internal.h` and source/graphics state directly)
5. `pipe.c` / `pipe-posix.c` / `pipe-windows.c`
6. `threading-posix.c` / `threading-windows.c`
7. `platform.c`, then `platform-nix*.c` / `platform-windows.c`

- Every test that touches files uses its own temp directory, relative to the
  ctest working directory, and removes it in teardown.
- No sleeps: synchronize on events, semaphores or joins. Before writing a test
  that waits for frames or audio, read
  [docs/knowledge/timing-tests.md](../knowledge/timing-tests.md): wait for the
  result, not a frame count, and when the `timing` resource lock applies.
- Before writing a test that touches something OBS's destroy path frees, read
  [docs/knowledge/test-leaks.md](../knowledge/test-leaks.md): free exactly what
  that path frees, or the asan job fails on the leak.
- Threading tests MUST be deterministic: 100 consecutive runs without a flake.
  Check it with the Tier 2 harness, which reruns the given tests in both the
  OFF and ON builds after the normal run, stopping at the first failure
  (`ctest --repeat until-fail:N`):
  `rust/tools/linux-validate/run.py --repeat 100 --tests 'test_threading|test_task'`
  (`tier2-validate/validate.sh` takes the same options on macOS;
  `validate.ps1 -Repeat 100 -Tests '...'` on Windows).
- Linux Tier 2's [known-flaky registry](../../test/cmocka/known-flaky.txt)
  is a merge-queue shield for tracked flakes, not an exemption from that
  100-run determinism rule for new threading tests. Every entry requires a
  test-name regex, an open issue number and a reason. The normal OFF/ON run
  retries its failed tests once only when every failure is registered;
  recovery emits a warning and step-summary line naming the test and issue.
  An unregistered failure or a second failure still fails the job. Remove
  entries when their tracking issues are resolved. Explicit `--repeat`
  determinism runs retain their first-failure behavior and never retry.
- Tier 3 parity for I/O code runs the oracle and the Rust shim against
  separate temp directories and compares the resulting files byte for byte,
  plus the return values.
- The `config-file` parity test MUST cover arbitrary INI input, including
  malformed lines.
- The threading and task ports add a loom or stress-style Rust test on top of
  parity.
- Per-OS files are ported per OS. A port is done only when that OS's Tier 2
  passes in CI.

### Port order and rules for Phase 5 (beyond util)

1. Graphics math in crate `obs-graphics`: `vec2.c`, then `vec3.c`, `vec4.c`,
   `quat.c`, `matrix3.c`, `matrix4.c`, `plane.c`, `bounds.c`, `axisang.c`,
   `math-extra.c`.
2. `media-io` in crate `obs-media-io`.
3. obs-websocket Tier 4 suite against the unchanged C++ plugin. Preserve it
   as the compatibility check required by `AGENTS.md`; the earlier
   [port proposal](websocket-port.md) is superseded.

- Tier 3 parity is exact bit equality (NaN == NaN) where the C is scalar and
  deterministic. Only where the C uses SIMD (`vec3`, `vec4`, `matrix4` via
  SIMDe) is a per-function ULP tolerance allowed; document it in the parity
  test file.
- The bitstream parsers (`obs-avc.c`, `obs-hevc.c`, `obs-av1.c`) get
  cargo-fuzz differential targets against the C oracle. Each runs at least 1
  hour with no mismatch outside documented exclusions.
- These and the later targets (`nal_diff`, `config_ini_diff`) run nightly
  through the local runner described in [fuzzing.md](fuzzing.md).
- Inputs that trigger C UB are excluded and listed. The `get_ue_golomb` UB is
  already fixed in C (#11, #17).
- obs-websocket gets a Tier 4 black-box suite covering every v5 request type,
  events, the auth handshake and error codes. It MUST pass against the
  unchanged C++ plugin on both libobs builds; the plugin is never ported.

### Port order and rules for plugins (Phase 7 pilot, Phase 11)

Phase 7 was a limited pilot, decided on #444: the gain filter's sample loop
(`gain_filter_audio` in `gain-filter.c.h`) in crate `obs-filters`, linked
through `obs-filters-plugin` (#7368). Its review found nothing blocking.
Plugin ports continue in Phase 11 (#7680), decided on #7687, in this order:

1. Media playback: decoder threads and frame cache (#7691).
2. Recording and streaming: the `obs-outputs` writers (#7692), the RTMP
   threads and socket loop (#7709), and the `ffmpeg-mux` helper (#7693).
3. Capture: PipeWire (#7694), and the game-capture pipe and process helpers
   (#7695).
4. The remaining `obs-filters` audio DSP (#7696).

The Rust VST3 host (#5534) was planned separately and does not wait for these.
`obs-transitions` comes later: it calls the graphics API more than it computes.

- **One thread-owning unit first.** The first unit that owns a thread gets a
  review like the pilot's before a second one starts. Units that own no thread
  do not wait for it.
- A unit may own threads and buffers. It may not load a vendor SDK, or need a
  device to be tested.
- Rust may call the public libobs C API, only through one binding crate that
  all plugin units share.
- The plugin's C entry points do not change: every `obs_source_info` callback,
  `obs_module_load` and the module's exports stay C, and a callback calls the
  port through helpers declared in one header per plugin, like
  `filters-dsp.h`. A pure DSP unit has one helper, called once per buffer,
  never per sample.
- The build links the helper the way `shared/happy-eyeballs` does: the
  plugin's `OBS::<plugin>-dsp` interface takes the Rust staticlib in the
  HYBRID backend and the C reference (an explicit unity group of the
  original loop) in the C backend. `obs-build` links the same staticlib into
  the production module and the C reference where it has no Rust archive.
- Tier 1: the cases of the plugin's existing cmocka test for that code, plus
  the edges it leaves out (missing planes, zero frames, the C's early
  returns), in the `obs-tests-core` binary.
- Tier 2: the plugin's unchanged cmocka tests link the plugin's `-dsp`
  interface in their test graph fragment, so they run against the Rust
  helper in the hybrid build. A plugin unit with no cmocka test gets a
  characterization test first (section above).
- Tier 3: the original C function, verbatim, in
  `rust/obs-c-oracle/legacy/`, compared with the Rust helper through both C
  ABIs by a proptest over the same buffers. Bit-exact with every NaN compared
  as one, unless the C uses SIMD (Phase 5's ULP rule then applies).
- Tier 4 ([black-box protocol tests](#tier-4--black-box-protocol-tests-external-network-api))
  applies only to a unit behind a network-facing surface. A buffer-only
  helper such as the gain loop has none, so Tier 4 does not apply to it; a
  later plugin unit that serves or parses a network protocol needs its Tier 4
  suite before it ships.
- Out of scope: `plugins/obs-websocket` (AGENTS.md), and any plugin whose
  unit needs a device or SDK to run.

### Port order for phases 8 to 13

The plan is #7676. Each phase there is a sub-issue, and each unit is a sub-issue
of its phase: claim a unit, not a phase. Phases 2 to 5 above are finished; their
rules still apply. What was left of Phase 6 moved into phases 9 and 10.

| Phase | Units, in order |
|---|---|
| 8, groundwork (#7677) | the ownership rules (#7683), then the live-C ratchet (#7684), the lifecycle stress test (#7685) and tracker cleanup (#7686) |
| 9, object lifetime (#7678) | reference counts (#7689); registries (#7702) and filters (#7703); scenes (#7704), then canvases and views (#7713); shutdown (#7716) last |
| 10, outputs, encoders and mixes (#7679) | output threads (#7705), then packet queues (#7714); encoders (#7706); video mixes (#7707), then video and audio reset (#7715). Async frames (#7690) and source audio (#7708) do not depend on the others |
| 11, plugins (#7680) | [the order above](#port-order-and-rules-for-plugins-phase-7-pilot-phase-11) |
| 12, graphics backends (#7681) | D3D11 (#6531), then its nightly build (#7688); OpenGL (#7648), slice 1 (#7697) before slice 2 (#7710) |
| 13, host adapters (#7682) | audio monitoring (#7711), Linux and BSD (#7698), Windows and macOS (#7699), and FFmpeg and graphics core (#7712), in any order; C reference units (#7700); the next plan (#7701) last |

- Phases 9 and 10 follow [Ownership ports](#ownership-ports).
- Phases 11 and 12 touch other files, so they run beside 9 and 10.
- If this table and a phase issue differ, the phase issue is right.

## Header-inline code (static inline functions and macros)

Code that lives entirely in a public header as `static inline` functions or
macros is compiled into every caller, so no symbol swap is possible.

- Exemption: Tier 2 for such a unit is (a) a layout test of every public struct
  it defines (`size_of`, `align_of`, every field offset against the oracle) and
  (b) the unchanged C tests passing OFF and ON.
- Do not modify the header.
- Tier 1 and Tier 3 still apply. The Rust equivalent, which Rust ports use when
  they manipulate those structs, gets a 1:1 port of the C test plus a
  differential test. That test runs against oracle wrappers that instantiate
  the inline functions as non-inline `oracle_*` functions.
- This currently covers `util/darray.h` (the `struct darray` layout is the
  contract), `util/deque.h` (`struct deque`), `util/serializer.h`
  (`struct serializer`), and the `static inline` helpers in `util/dstr.h`
  (the `struct dstr` layout is the contract).
  `util/dstr.c` itself is ported with the normal workflow.

## Ownership ports

An ownership port moves the **state** of a libobs object to Rust, not only the
logic that decides about it. #6149 did this first, for `obs_view`. Phases 9
and 10 (#7678, #7679) repeat it for sources, scenes, canvases, outputs,
encoders, video mixes and the core state. These rules are on top of the four
tiers and the workflow above.

The point is one owner and one copy of each fact. Most of the rules below
exist because the C tests reach into the same structs. When a unit is ready to
let go of those fields, its tests can go too: see
[Retiring C tests of private code](#retiring-c-tests-of-private-code).

### Mechanism

- Append `void *state` to the C struct, after its last field. Rust allocates
  the state in the object's init function and frees it in the object's free
  function. There is one free path. Do not copy the whole struct to a
  `#[repr(C)]` Rust type.
- Fields keep their order and their offsets inside their own struct. A struct
  that embeds it does shift: `obs_view` is inside `obs_canvas`, so `mix` moved.
  `obs_context_data` is the first member of every object, so a slot there
  shifts all of them. Prefer a slot in the outer object. These headers are
  private, so a shift is allowed, but update the layout tests.
- **A NULL `state` is legal.** C tests build objects by hand (`struct obs_source
  source = {0}`) and pass them to libobs, which never initialized them. The
  owner's accessors then read and write the C field, and nothing else.
- No Rust reference (`&` or `&mut`) covers the C struct. Reach a C field
  through a raw pointer to that field, and a `volatile` field through an
  atomic at its address.
- **Free memory with the allocator that made it.** Use `Box` for memory that
  only Rust allocates and frees, such as the state. A block that a C test
  allocates with `bzalloc()` and libobs frees, or the other way round, must use
  the Rust `bmem` port (`obs_util::ffi::bmem`). The control blocks of #7689 are
  an example.
- When memory runs out, `Box` aborts, while `bmalloc()` and `bzalloc()` call
  `bcrash()`, which runs the crash handler. List this as an intentional
  difference.

### Field classes

Choose the class of every field that the unit moves before the first commit,
and write the classes in the claim comment. The
[tables](#field-classes-per-struct) give the current answer.

| Class | When | Where the value lives |
|---|---|---|
| **R**, Rust only | no C test and no live C outside the owner names the field | in the Rust state; the hybrid does not write the C field of an object that has a state |
| **M**, mirrored | C tests read it, or write it only on an object they built by hand; or live C reads it | in the Rust state, plus a one-way copy in the C field |
| **C**, C-stored | a C test writes it on an object that libobs created; or it is a list, a lock or a thread handle that a C test names | in the C field only |

- **C-stored does not mean unowned.** The Rust module is the only production
  code that reads or writes the field, through one accessor that returns its
  address. A list there keeps its C layout (`DARRAY`, `struct deque`), and
  Rust pushes to it, takes from it and releases what it holds. What is
  forbidden is a second copy, because a test's write would not reach it. A
  unit can fix its crash class this way without moving the bytes. This is the
  common case, not the exception: C tests pin 74 of the 172 fields of
  `obs_source`, 48 of 78 in `obs_output` and 27 of 58 in `obs_encoder`.
- **Mirror in one direction.** The owner writes the state and the mirror in
  the same critical section, or with the same atomic ordering if there is no
  lock. While there is a state, the owner never reads the mirror. Only the
  accessors touch it.
- **Mirror only what fits in the object:** numbers, pointers, fixed arrays and
  the links of an intrusive list. A `DARRAY`, `deque` or hash table is R or C,
  never M, because its copy would need its own allocation.
- **A derived snapshot is not a second copy** if only the owner builds it, in
  the same critical section as the change, and no C test changes the list on a
  live object. This is how readers of `filters` can avoid the live list (#7703).
- **Fields that must agree share a class,** the strictest of the group: a list
  and its order array, a value and its `_set` flag, both counts of a control
  block.
- **Live C that writes the field goes first.** Move those writes behind the
  owner's accessors in a C-only, behavior-neutral commit, as #6149 did. The
  field is C until then.
- **Changing a class** in the tables is part of the port's PR. To move a field
  from C to M, name each test write and show why no assertion depends on it. A
  green run alone is not enough: the test may no longer test anything.

### Locks

- One lock guards a field: a Rust lock, or the existing C mutex. Never both.
- Keep the C mutex if a C test names it or if live C still locks it. Tests
  probe these mutexes with `pthread_mutex_trylock`. With a Rust lock in its
  place, such a probe fails, or passes without testing anything. Today a test
  names almost every mutex in these structs.
- One guard type locks the C mutex and unlocks it on drop. The state that the
  mutex guards is reachable only through that guard. `AsyncFrames::lock()` in
  `rust/obs-source/src/ffi/async_frames.rs` (#7690) is an example.
- Lock order does not change in an ownership port. One exception, a commit or
  PR of its own: a source's `async_mutex` and the graphics context (#7690).
  **The rule: never enter graphics while you hold a source's `async_mutex` or
  `filter_mutex`.** A thread that needs both enters graphics first, as a draw
  does: any thread may call `obs_source_video_render()` inside
  `obs_enter_graphics()`, which takes `async_mutex` for the current frame and
  `filter_mutex` for the first filter. So `async_tick()` decides under
  `async_mutex`, releases it, and only then makes textures; in Rust the
  texture step wants the `Released` token that giving up the guard makes, so
  the wrong order does not compile there.
  `test_source_async_tick_lock_order` deadlocks if the order is wrong.
  The Rust `gs_enter_context` checks the rule on the outermost entry
  (`obs_util::lock_order`): a build logs a violation once per filter id, and
  `OBS_LOCK_ORDER_FATAL=1` makes it abort, which Tier 2 sets for every test.
  An adapter that holds one of the two locks while other code runs calls
  `lock_order::locked` and `unlocked`.
- Do not hold a guard while a plugin callback, signal or `obs_enum_*` callback
  runs, unless the C did and a test pins it.

### Threads

- A thread's handle has one owner, and the owner joins it. No detach. Dropping
  a `std::thread::JoinHandle` detaches the thread, so the owner's `Drop` must
  join.
- A thread never joins itself. If it ends its own object, it passes its handle
  to the destruction queue.
- The thread holds a counted reference to the state it uses, so that a destroy
  cannot free it first.
- A handle that a C test names stays a `pthread_t` in its C field, until those
  cases are retired. `test_output_can_begin_data_capture.c` started its own
  thread in `end_data_capture_thread` and expected libobs to join it (#7705).
- Join only a thread that marked itself finished, and wait for that mark on a
  condition variable. A join on a thread that still runs can deadlock on a lock
  that the joining thread's caller holds (`rust/obs-output/src/output_threads.rs`,
  #7705).

### Accessors

- The PR that moves a field removes the accessors that the move makes
  redundant from the hybrid build. An M or C field keeps one accessor per
  group.
- Removing a file from the hybrid build does not delete it. 99 test targets
  compile 42 of the live accessor files themselves. Keep a file while the C
  reference, an oracle wrapper or a test target compiles it.
- `ci/test_build_groups.py` wants every implementation file in a unity group.
  If only a `test/cmocka/*-link-support.c` wrapper still compiles the file, add
  it to `TEST_ONLY` in that check. The check fails once nothing compiles the
  file; then delete the file, its wrapper and its line together.
- Add a check like `ci/test_view_field_access.py`: it lists the only files that
  may touch the moved fields, and the C tests that do.

### Tests

- **Tier 2** covers the object with a state and the object without one.
  `rust/obs-core/tests/obs_core/view_layout.rs` shows how.
- **Tier 3 exception for a race.** If the C has the race that the unit
  removes, parity covers the sequential behavior only. The race gets its own
  test, which fails on the original C. If it cannot fail reliably there, make
  it deterministic with a hook or a barrier, or show the ThreadSanitizer
  report. List the difference as for any intentional difference (Tier 3).
- **Run `tsan-rust` on the unit's tests** when a port moves field accesses to
  Rust. The `tsan` pass does not see an access that Rust makes through a raw
  pointer, so a race that it reported in C goes silent with the port. Put the
  tests, the number of runs and each new report in the PR. How:
  [local-sanitizers.md](../knowledge/local-sanitizers.md#races-in-rust-code-tsan-rust)
  (#7940).
- **Tier 3 needs hooks per unit.** One owner replaces accessors that several
  oracles used to record. Compile the owner's production adapters once in
  `obs-c-oracle`, with a table of hooks for the calling thread; a NULL hook makes
  the real call. Each oracle installs its own recorder and removes it again.
  A step that the owner now does itself is no longer a call to record, so
  compare the state it leaves. `rust/obs-c-oracle/oracle/source_async_frames.h`
  (#7690) is an example.
- **Speed.** A field behind `state` costs one more pointer load. If the unit is
  on a per-frame, per-packet or audio path, record the benchmark against C and
  stay within the 10% hot-path bound of
  [release-criteria.md](release-criteria.md). Load the state once per call,
  not once per element (#6576). The first `obs_source` unit measures this.

### After the C reference is gone

The original libobs C is going away (#7700). `OBS_LIBOBS_BACKEND=C` is retired,
and the original survives only as the test oracle in
`rust/obs-c-oracle/legacy/`. White-box tests are the 439 cmocka targets that
include a private libobs header or source. This is what they link with once a
unit's original has moved there:

1. **A target that links `OBS::libobs`** (399 of them) does not change. It
   links hybrid `libobs`, which is the library it has to check. While the
   `libobs-c-reference` target still exists, its unity group compiles the
   original from `legacy/`, so mode `OFF` keeps working. Mode `OFF` ends when
   that target is removed, and Tier 3 is then the only comparison with the
   original.
2. **A target that compiles the original itself** (81 of them; all but 3 also
   link `OBS::libobs`) keeps compiling it, from `legacy/`. Its `sources` entry
   in `test/cmocka/build/test-graph.d/` changes; the test does not. Such a test
   checks the oracle.
3. **A test that `#include`s the original by path** cannot be edited. Keep the
   path below `legacy/`, for example `legacy/libobs/obs-audio.c.h`, and add
   `rust/obs-c-oracle/legacy` to the include directories of its target. Two
   tests use a `../../libobs/` path and need a one-line forwarding file at the
   old place.

The mirror does not end there. A field stays in the struct while a C test, live
C, an oracle wrapper or a file in `legacy/` names it. Retiring a unit's C
therefore frees only R fields, and only once the oracle does not use them.

Such a test does not pin a field forever: see the next section.

### Retiring C tests of private code

Maintainer decision, 2026-12-24: C tests that pin private code may be retired
once Rust tests cover the same checks, so that the legacy C behind them can go.
This is standing permission. Do not ask for each unit. "Uses a private field"
does not mean "tests only internals": in a sample of 12 such tests, 9 checked
behavior that a user or plugin can see. That is why coverage comes first.

1. **What may be retired,** once the hybrid build runs the Rust replacement:
   - (a) a case that uses private struct fields, directly or through a helper
     or setup function;
   - (b) a case that calls a `static` or unexported C function, for example by
     including a `.c.h` file.
2. **Targets that compile replaced C:** first point the target at hybrid
   `libobs` or the Rust library. Change only its entry in
   `test/cmocka/build/test-graph.d/`. If a twin target already runs the same
   source against Rust, remove only the C target. Otherwise rule 1 applies to
   each case.
3. **Never retire** a case that uses only public headers and exported
   functions, a test of a public layout, a `plugins/obs-websocket` test, or a
   Tier 3 test. If it compiles old C, point it at the Rust library.
4. **Coverage first.** Every check of a retired case maps to a named Rust test
   that passes before the C case goes. A check of a private layout alone may
   map to `layout-only`, with a reason.
5. **Same level.** Behavior visible through the C API, a process or a file is
   tested there, not only on the Rust type. A test written for a bug names its
   issue and fails without the fix.
6. **One planted fault for each group of related checks.** Break the Rust code
   on purpose: the Rust test must fail, and so must the C test if it runs that
   code. If the C test runs only old C, plant the same fault in a scratch copy
   of the C. Do this before the fields move.
7. **Tests of threads, lifetime or memory** keep their repeat counts, failure
   injection and sanitizer lanes. Other tests do not need them.
8. **Ledger.** The PR adds `ci/retired-c-tests/<issue>.json` with one row for
   each case: the case, its kind, its checks, the Rust tests and the bug it
   guards. `./lint` fails if a case or target disappears without a row, or if a
   named Rust test does not exist. **Retire nothing until that check is on
   master.** The format, and what the check leaves to the reviewer:
   [retired-c-tests.md](retired-c-tests.md).
9. **Mixed files:** remove only the retired cases and the helpers that nothing
   uses any more. Do not touch the other cases. When no case is left, delete
   the file, its graph entry and its registry entries.
10. **One unit at a time,** as a separate commit in the port's PR. If that is
    too large to review, land the Rust coverage first.
11. **Finish the job.** Remove the freed fields, mirrors and accessors in that
    PR or in a named follow-up, update the
    [tables](#field-classes-per-struct) and book the live-C ratchet. The oracle
    uses the private header too. Where it needs the old layout, give it a
    frozen copy under `rust/obs-c-oracle/legacy/`, and never pass it an object
    of hybrid `libobs`.
12. **A failing C test is a bug in the port** until the PR shows that the check
    was about the private layout only. Never change an assertion to match the
    Rust result.
13. **Removed features.** A test whose feature the maintainer removed goes with
    a ledger row of kind `feature-removed`. The row names the issue or PR with
    that decision and says what was removed; it needs no Rust tests. The
    reviewer confirms that the removal was really decided and that the code is
    gone from both the C and the Rust side. A port never uses this kind.

### Worked example: `obs_view`

`rust/obs-core/src/view.rs` has the state, `rust/obs-core/src/ffi/view.rs` the
accessors, and `libobs/obs-view-mirror.c.h` the mirror. `channels` and `type`
are M: `test_canvas_render.c` and `test_canvas_channel_getter.c` write
`channels` on canvases they built by hand, and the live `obs-audio-seam.c.h`
reads it. So the mirror cannot go away in #7713. `channels_mutex` is C.

It differs from the rules above in these points. Do not copy them:

- The plan in #6149 kept the C fields for the C reference only. The merged code
  mirrors every write, because the tests need it.
- There is no guard type. `Host::lock` and `Host::unlock` are separate calls,
  and "the channel lock is the caller's" is only a comment.
- The state holds sources as plain addresses. Their references are counted by
  hand.
- There are two free paths: `obs_view_free()`, and `obs_main_view_free()` in
  `obs.c.h`, which calls `obs_view_state_free()`.

### Field classes per struct

Measured on master `f0b6fc55c` with a libclang pass over the live unity groups
and the C tests. It counts a write through a pointer to an object that libobs
may have created as a write on a live object. Before you port a group, search
`test/cmocka` for its fields again, because tests are added every day. The tests
named are examples, without their `test_` prefix; "by hand" means that the
test writes the list only on an object it built. "Live C" lists files, apart
from accessors, that use an R field and must be ported or changed first.

The hotkey, module, service and display tables below (#7784) were measured on
master `f99fe5e83b` by inspecting the headers, the live C and the C tests; they
are not a libclang pass. `uv run ci/live_c_ratchet.py --report` at that commit
reports 590 live files and 37,133 lines (core: 520 files / 27,168 lines),
including 512 accessor files / 25,009 lines, plus 1,038 ported reference files
/ 65,436 lines. No port is done here; these tables inform Phase 13 (#7682) and
#7701.

#### `obs_context_data`, `obs_weak_ref` (#7689, #7702)

`obs_context_data` has no state slot, so there is no place for an M or R value.
Until a unit gives the values another home (a slot, or for the links a registry,
#7702), every field of this struct is C-stored, with one owner. M and R below say
what the C tests allow after that.

| Group | Fields | Class | C tests that decide it |
|---|---|---|---|
| Reference counts | `refs`, `weak_refs` | C | `encoder_destroy`, `enum_sources`, `source_video_render` |
| Control block pointer | `control` | C (#7689) | `canvas_channel_getter`, `output_strong_ref` |
| Name and plugin data | `name`, `data` | C | `output_get_name`, `output_start` |
| Identity | `uuid`, `type`, `private`, `destroy`, `owner` | M | `object_ref`, `canvas_readonly_getters` |
| Settings and handlers | `settings`, `signals`, `procs` | M | `encoder_defaults_dispatch`, `output_handler_getters` |
| List links | `next`, `prev_next` | M | `encoder_destroy`, `output_destroy` |
| Hash links | `hh`, `hh_uuid` | R | none. Live C: `obs.c.h`, `obs-canvas.c.h`, `obs-shutdown-detach.c.h` |
| Hotkeys | `hotkeys`, `hotkey_pairs` | R | none. Live C: `obs-hotkey.c.h` |
| Hotkey data | `hotkey_data` | M | `encoder_create` |
| Rename cache | `rename_cache` | R | none |
| Locks | `mutex`, `rename_cache_mutex` | C | `output_create`, `pthread_init_failures` |

So Rust allocates and frees the control block (#7689), but its counts stay at
the offsets of `struct obs_weak_ref`, as atomics in place.

The registries of #7702 write `next` and `prev_next` under the type's mutex. A
remove reads `prev_next` before it takes that mutex, as an atomic, because C
tests pin that an unlisted context takes no lock.
`ci/test_context_registry_access.py` refuses other uses in live C.

#### `obs_source` (#7690, #7703, #7708)

| Group | Fields | Class | C tests that decide it |
|---|---|---|---|
| Embedded structs | `context` (above), `info` | C, not moved | `canvas_render`, `audio_seam` |
| Flags at creation | `default_flags`, `last_obs_ver`, `owns_info_id` | M | `source_default_flags` |
| User flags | `flags` | C | `source_duplicate` |
| Activation, destruction | `show_refs`, `activate_refs`, `destroying`, `defer_update_count` | C | `source_activate`, `source_audio_input` |
| Visible state | `removed`, `temp_removed`, `active`, `showing`, `enabled`, `texcoords_centered` | M | `source_removed`, `source_video_tick_entry` |
| Audio timing | `timing_set`, `timing_adjust`, `last_frame_ts`, `last_output_frame_ts`, `last_sys_timestamp`, `audio_ts` | C | `source_async_update_video`, `audio_clock_drift` |
| Audio timing, next packet | `resample_offset`, `next_resample_in_ts`, `next_audio_ts_min`, `next_audio_sys_ts_min` | M | `source_audio_input`, `source_show_preloaded_video` |
| Own audio clock | `own_clock_timing_adjust`, `own_clock_timing_set`, `own_clock_drift` | R | none |
| Audio input buffers | `audio_input_buf`, `last_audio_input_buf_size` | C | `source_audio_output`, `audio_clock_drift` |
| Audio output buffers | `audio_output_buf`, `audio_mix_buf`, `audio_pending`, `audio_is_duplicated` | C | `source_audio_render_entry`, `scene_audio_render` |
| Known-zero output | `audio_output_zero_channels` | C, with `audio_output_buf` | none |
| Audio state | `audio_failed`, `audio_active`, `pending_stop`, `sample_info`, `resampler`, `audio_data`, `audio_storage_size`, `last_sync_offset` | M | `source_audio_input`, `source_audio_active` |
| Audio tick list | `next_audio_source`, `prev_next_audio_source` | M | `audio_seam`, `source_init_finalize_state` |
| Volume and mixers | `volume`, `user_volume`, `muted`, `user_muted`, `sync_offset`, `audio_mixers` | C | `source_duplicate`, `source_audio_volume_apply` |
| Balance | `balance` | R | none |
| Audio actions | `audio_actions` | C | `source_audio_volume_apply` |
| Callback lists | `audio_cb_list`, `caption_cb_list` | C | `source_audio_capture_callbacks`, `source_caption_callbacks` |
| Audio profiler counters | `audio_queue_frames`, `audio_buffering_added_ms`, `audio_frames_dropped`, `audio_restarts`, `audio_filter_ns`, `audio_filter_calls`, `audio_filter_max_ns` | R | none |
| Async frames | `async_frames`, `async_cache`, `cur_async_frame`, `prev_async_frame` | C | `source_async_cache`, `source_output_video_internal` |
| Async preload frame | `async_preload_frame` | M | `source_preload_video_internal` |
| Async playback | `async_active`, `async_rendered`, `async_textures_stale`, `async_update_texture`, `async_unbuffered`, `async_decoupled`, `async_last_rendered_ts` | C | `source_async_update_video`, `source_async_tick_entry` |
| Async format and size | `async_format`, `async_width`, `async_height`, `async_full_range`, `async_trc`, `async_gpu_conversion`, `async_channel_count`, `async_texture_formats`, `async_convert_width`, `async_convert_height`, `async_rotation`, `async_flip`, `async_linear_alpha` | M | `source_async_texture_size`, `source_frame_wrappers` |
| Async cache format | `async_cache_format`, `async_cache_width`, `async_cache_height`, `async_cache_full_range`, `async_cache_trc` | C, with `async_cache` (#7690) | `source_async_cache` |
| Clock compensation | `async_compensation`, `own_clock_compensation`, `last_async_compensation` | M | `source_async_flag_pair` |
| Async textures | `async_textures`, `async_prev_textures` | C | `source_async_texture_size` |
| Render targets | `async_texrender`, `async_prev_texrender`, `color_space_texrender` | M | `source_async_textures`, `source_convert_render` |
| Async profiler counters | `async_queue_seen`, `async_frames_received`, `async_frames_dropped`, `async_frames_refused` | R | none |
| Deinterlacing | `deinterlace_mode`, `deinterlace_top_first`, `deinterlace_offset`, `deinterlace_frame_ts`, `deinterlace_effect`, `deinterlace_half_duration` | M | `source_deinterlace_seam` |
| Deinterlacing, per tick | `deinterlace_rendered` | C | `source_video_tick_entry` |
| Filter list | `filters` | C | `source_enum_filters`, `source_filter_index` (both by hand) |
| Filter links | `filter_parent`, `filter_target`, `rendering_filter` | M | `source_filter_relationship_getters` |
| Filter walks | `filter_walks`, `filter_changes`, `parked_filters` | R | none |
| Filter rendering | `filter_texrender` | C | `source_video_tick_entry` |
| Filter rendering, private | `allow_direct`, `filter_bypass_active` | R | none |
| Backdrop | `backdrop_enabled` | R | none. Live C: `obs.c.h` |
| Hotkey ids | `mute_unmute_key`, `push_to_mute_key`, `push_to_talk_key`, `monitor_on_off_key` | M | `source_audio_hotkeys` |
| Push to mute or talk | `push_to_mute_enabled`, `push_to_mute_pressed`, `user_push_to_mute_pressed`, `push_to_mute_delay`, `push_to_mute_stop_time`, `push_to_talk_enabled`, `push_to_talk_pressed`, `user_push_to_talk_pressed`, `push_to_talk_delay`, `push_to_talk_stop_time` | C | `source_muted_volume` |
| Transition progress | `transition_start_time`, `transition_duration`, `transition_mode`, `transition_manual_val`, `transition_manual_target`, `transition_manual_torque`, `transitioning_video`, `transitioning_audio` | C | `source_transition_audio` |
| Transition state | `transition_source_active`, `transition_texrender`, `transition_actual_cx`, `transition_actual_cy` | M | `source_transition_audio`, `source_base_size` |
| Transition setup | `transition_sources`, `transition_manual_clamp`, `transition_alignment`, `transition_cx`, `transition_cy`, `transition_fixed_duration`, `transition_use_fixed_duration`, `transition_scale_type`, `transition_matrices` | R | none |
| Monitoring | `monitoring_type` | C | `source_audio_output` |
| Monitoring switch | `monitoring_enabled` | M | `audio_seam` |
| Monitor | `monitor`, `monitor_only_muted`, `monitoring_mix_source` | R | none. Live C: `monitoring-mix.c.h` |
| Media actions | `media_actions` | C | `source_media_actions` |
| Canvas | `canvas` | C | `scene_size`, `scene_dimensions` |
| Other | `private_settings` | M | `source_private_settings` |
| Locks | `filter_mutex`, `async_mutex`, `audio_buf_mutex`, `audio_actions_mutex`, `audio_mutex`, `audio_cb_mutex`, `caption_cb_mutex`, `media_actions_mutex`, `transition_mutex`, `transition_tex_mutex` | C | `source_init_state`, `source_filter_backup` |

#### `obs_scene`, `obs_scene_item` (#7704)

| Group | Fields | Class | C tests that decide it |
|---|---|---|---|
| Scene | `source`, `is_group` | M | `scene_group_queries`, `scene_source_getters` |
| Scene size | `custom_size`, `cx`, `cy`, `absolute_coordinates`, `last_width`, `last_height` | C | `scene_duplicate` |
| Scene, private | `id_counter`, `list_generation` | R | none |
| Item list | `first_item`, `prev`, `next` | M | `scene_group_enum_items`, `sceneitem_order_position` |
| Item count | `ref` | C | `sceneitem_release` |
| Item state | `removed`, `active_refs`, `user_visible`, `selected`, `locked` | M | `sceneitem_addref`, `scene_item_state_getters` |
| Item visibility | `visible` | C | `scene_audio_render` |
| Item identity | `id`, `is_group`, `is_scene`, `source` | M | `scene_group_queries`, `scene_item_id` |
| Item parent | `parent` | C | `sceneitem_force_update_transform` |
| Item transform input | `pos`, `scale`, `rot`, `align`, `bounds_type`, `absolute_coordinates`, `last_width`, `last_height`, `scale_ref`, `bounds` | C | `sceneitem_force_update_transform`, `scene_item_coords` |
| Item bounds and crop | `bounds_align`, `crop_to_bounds`, `bounds_crop`, `crop` | M | `scene_item_bounds_setters`, `scene_item_crop_setter` |
| Item transform output | `output_scale`, `draw_transform`, `box_transform`, `box_scale` | M | `sceneitem_matrix_getters` |
| Item deferral | `update_transform`, `defer_update` | C | `sceneitem_force_update_transform` |
| Item group resize | `defer_group_resize` | M | `sceneitem_addref` |
| Item group resize, private | `update_group_resize` | R | none |
| Item hotkeys | `toggle_visibility` | M | `scene_add_internal` |
| Item blending | `scale_filter`, `blend_method`, `blend_type` | M | `scene_item_blending_method` |
| Item texture, audio actions | `item_render`, `audio_actions` | C | `scene_video_tick`, `scene_audio_render` |
| Item transitions | `show_transition`, `hide_transition`, `show_transition_duration`, `hide_transition_duration`, `private_settings` | M | `scene_item_transition_getters` |
| Locks | `video_mutex`, `audio_mutex`, `actions_mutex` | C | `scene_item_bounds_getters`, `scene_audio_actions` |

#### `obs_canvas`, `obs_view` (#7713)

| Group | Fields | Class | C tests that decide it |
|---|---|---|---|
| Canvas flags | `flags` | M | `canvas_flags_getter`, `canvas_render` |
| Canvas video info | `ovi` | C | `scene_canvas_size`, `scene_dimensions` |
| Canvas sources | `sources` | C | `canvas_clear_mix` (by hand) |
| Canvas sources lock | `sources_mutex` | R | none |
| Canvas mix | `mix` | C | `core_texture_activity`, `get_video` |
| Embedded structs | `context`, `view` | C, not moved | `canvas_render` |
| View | `channels`, `type` | M (done, #6149) | `canvas_render`, `canvas_channel_getter` |
| View lock | `channels_mutex` | C | `canvas_channel_getter` |

#### `obs_output` (#7705, #7714)

`obs-output.c.h` is live C that still writes many of these fields.

| Group | Fields | Class | C tests that decide it |
|---|---|---|---|
| Embedded structs | `context` (above), `info` | C, not moved | `output_can_begin_data_capture` |
| Activity | `active`, `starting`, `data_active`, `valid`, `stop_code`, `paused`, `pause` | C | `output_actual_start`, `output_signal_stop` |
| Stop flags | `stop_state` | R (done, #7705) | none |
| End-capture thread | `end_data_capture_thread` | R (done, #7705) | none |
| End-capture flags | `end_data_capture_thread_active`, `end_data_capture_thread_joinable` | M (done, #7705) | `encoder_shutdown_unstarted`, `output_destroy`, `output_end_data_capture` |
| Reconnect threads | `reconnect_thread`, `reconnect_thread_active`, `reconnect_threads_running` | M (done, #7705) | `output_reconnect_thread_end`, `output_reconnect_route`, `output_signal_stop` |
| Reconnecting | `reconnecting` | C | `output_reconnect_thread_end` |
| Events | `stopping_event`, `reconnect_stop_event` | C | `output_actual_stop` |
| Reconnect timing | `reconnect_retries`, `reconnect_retry_cur_msec`, `reconnect_retry_exp` | C | `output_signal_stop` |
| Reconnect settings | `reconnect_retry_sec`, `reconnect_retry_max`, `reconnect_callback` | M | `output_create`, `output_reconnect_callback` |
| Packet queue | `interleaved_packets`, `queue_order` | C | `output_interleave` (by hand) |
| Queue batch, keyframe groups | `interleaver_max_batch_size`, `keyframe_group_tracking` | C | `output_begin_data_capture`, `output_actual_stop` |
| Interleave timing | `received_video`, `received_audio`, `video_offsets`, `audio_offsets`, `highest_video_ts`, `highest_audio_ts` | M | `output_interleave` |
| Packet lists | `pkt_callbacks`, `encoder_packet_times` | C | `output_interleave` (by hand) |
| Delay | `delay_data`, `delay_sec`, `active_delay_ns`, `delay_active`, `delay_capturing`, `delay_restart_refs` | C | `output_start`, `output_stop` |
| Delay settings | `delay_flags`, `delay_cur_flags`, `delay_callback` | M | `output_delay` |
| Captions | `caption_tracks` | C | `output_actual_start` |
| Counters at start | `starting_drawn_count`, `starting_lagged_count`, `total_frames`, `delivered_packet` | C | `output_actual_start`, `output_begin_data_capture` |
| Raw audio and video | `video`, `audio`, `audio_start_ts`, `video_start_ts`, `audio_size`, `planes`, `sample_rate` | C | `output_begin_data_capture` |
| Raw audio buffers | `audio_buffer`, `total_audio_frames`, `audio_data` | R | none. Live C: `obs-output.c.h` |
| Encoders and service | `video_encoders`, `audio_encoders`, `service` | C | `output_can_begin_data_capture` |
| Size | `scaled_width`, `scaled_height` | C | `output_video_encoder_setters` |
| Conversion, mixers | `video_conversion`, `video_conversion_set`, `audio_conversion`, `audio_conversion_set`, `mixer_mask` | M | `output_conversion_callbacks`, `output_mixer_setters` |
| Other | `owns_info_id`, `last_error_message`, `profiler_serial` | M | `output_create`, `output_get_last_error` |
| Profiler | `profiler` | R | none. Live C: `obs-output.c.h` |
| Locks | `interleaved_mutex`, `delay_mutex`, `pkt_callbacks_mutex` | C | `output_delay`, `output_interleave` |

#### `obs_encoder`, `obs_encoder_group` (#7706)

`obs-video-gpu-encode.c.h` is live C that still writes some of these fields.

| Group | Fields | Class | C tests that decide it |
|---|---|---|---|
| Embedded structs | `context` (above), `info`, `orig_info` | C, not moved | `encoder_create` |
| Started state | `active`, `paused`, `pause`, `initialized`, `gpu_encode_failed` | C | `encoder_initialize`, `encoder_start` |
| Connections | `callbacks`, `outputs` | C | `encoder_start`, `encoder_outputs` |
| Pairing | `paired_encoders`, `first_received` | C | `encoder_shutdown` |
| Group membership | `encoder_group` | M | `encoder_group_lifecycle` |
| Timing | `start_ts`, `start_ts_set`, `offset_usec`, `cur_pts`, `timebase_num`, `timebase_den`, `frame_rate_divisor_counter`, `encoder_packet_times` | C | `encoder_shutdown`, `encoder_unbind_video` |
| Timing, read only | `first_raw_ts`, `frame_rate_divisor`, `fps_override`, `encoded_frames` | M | `encoder_media_getters`, `encoder_counter_getters` |
| Video size | `scaled_width`, `scaled_height`, `original_video` | C | `output_video_encoder_setters`, `encoder_unbind_video` |
| Video settings | `gpu_scale_type`, `preferred_format`, `preferred_space`, `preferred_range`, `media` | M | `encoder_preferred_color_setters` |
| Audio format | `samplerate`, `planes`, `blocksize`, `framesize`, `framesize_bytes`, `mixer_idx`, `audio_output_buffer` | M | `encoder_audio_buffers` |
| Audio input | `audio_input_buffer` | C | `encoder_audio_buffers` (by hand) |
| Regions of interest | `roi`, `roi_increment` | C | `encoder_roi_state_getters` (by hand) |
| Reconfigure | `reconfigure_requested`, `last_handled_reconfigure_request` | M | `encoder_update` |
| Reconfigure, private | `last_reconfigure_request` | R | none |
| Other | `owns_info_id`, `last_error_message` | M | `encoder_error_ownership` |
| Profiler | `profile_encoder_encode_name`, `profiler_serial`, `profiler_ns`, `profiler_calls`, `profiler_max_ns` | R | none |
| Locks | `init_mutex`, `callbacks_mutex`, `outputs_mutex`, `roi_mutex`, `last_error_mutex` | C | `encoder_init` |
| Group members | `encoders` | C | `encoder_group_lifecycle` |
| Group state | `num_encoders_started`, `start_timestamp`, `reconfigure_request`, `next_pts`, `encoders_updated_next_pts`, `encoders_reconfigured`, `reconfigure_again` | C | `encoder_group_move`, `encoder_remove_connection` |
| Group settings | `destroy_on_stop`, `frame_rate_divisors_lcm` | M | `encoder_group_lifecycle` |
| Group lock | `mutex` of the group | C | `encoder_group_lifecycle` |

#### `obs_core_video_mix` (#7707)

Most of this struct is private already. Its live C users are `obs-video.c.h`,
`obs-video-gpu-encode.c.h`, `obs.c.h` and `obs-windows.c.h`, which #7707 ports.

| Group | Fields | Class | C tests that decide it |
|---|---|---|---|
| Identity | `view`, `video`, `ovi`, `mix_audio` | M | `audio_seam`, `canvas_video_getter` |
| Raw activity | `raw_active` | C | `video_active` |
| Activity | `gpu_encoder_active`, `using_nv12_tex`, `using_p010_tex` | M | `video_active`, `core_texture_activity` |
| Main texture | `render_texture`, `texture_rendered` | M | `get_main_texture` |
| Mapped surfaces | `mapped_surfaces` | M | `video_unmap_last_surface` |
| GPU encoders | `gpu_encoders`, `gpu_encoder_mutex` | C | `encoder_error_stop` |
| Textures and surfaces | `active_copy_surfaces`, `copy_surfaces`, `convert_textures`, `convert_textures_encode`, `copy_surfaces_encode`, `backdrop_texture`, `output_texture`, `lanczos_temp_texture`, `render_space`, `texture_requested`, `textures_copied`, `texture_converted`, `cur_texture` | R | none |
| Frame info queues | `vframe_info_buffer`, `vframe_info_buffer_gpu` | R | none |
| Previous activity | `gpu_was_active`, `raw_was_active`, `was_active` | R | none |
| GPU encode thread | `gpu_encode_thread`, `gpu_encode_thread_initialized`, `gpu_encode_stop`, `gpu_encode_semaphore`, `gpu_encode_pending_posts`, `gpu_encode_inactive`, `gpu_encoder_queue`, `gpu_encoder_avail_queue` | R | none |
| GPU encode teardown | `gpu_encoder_lifecycle_mutex`, `gpu_encoder_teardown_cond`, `gpu_encoder_tearing_down`, `gpu_encoder_stop_waiters` | R | none |
| Conversion | `gpu_conversion`, `conversion_techs`, `conversion_needed`, `conversion_width_i`, `conversion_height_i`, `color_matrix` | R | none |
| Encoder-only mix | `encoder_only_mix`, `encoder_refs` | R | none |

#### Core state (#7702, #7707, #7708, #7715, #7716)

Fields of `obs_core_video`, `obs_core_audio` and `obs_core_data`. `obs.c.h` is
the main live C user.

| Group | Fields | Class | C tests that decide it |
|---|---|---|---|
| Video thread | `video_thread`, `thread_initialized` | R | none |
| Video reset lock | `reset_mutex` | C until `obs.c.h` is ported, then R | none |
| Video timing | `video_frame_interval_ns`, `stats`, `sdr_white_level`, `hdr_nominal_peak_level`, `graphics` | M | `video_level_queries`, `video_info_query` |
| Video timing, private | `video_half_frame_interval_ns` | R | none |
| Mix and group lists | `mixes`, `ready_encoder_groups` | C | `canvas_clear_mix`, `video_start_ready_encoder_groups` |
| Video tasks | `tasks` of `obs_core_video` | R | none |
| Effects that tests set | `default_effect`, `solid_effect`, `bicubic_effect`, `lanczos_effect`, `area_effect`, `bilinear_lowres_effect`, `transparent_texture` and the eight `deinterlace_*_effect` fields | M | `video_scale_effect_pointers`, `source_deinterlace_seam` |
| Other effects | `default_rect_effect`, `opaque_effect`, `repeat_effect`, `conversion_effect`, `premultiplied_alpha_effect`, `point_sampler`, `backdrop_pass` | R | none |
| Audio tick lists | `render_order`, `root_nodes`, `buffered_timestamps`, `tasks` of `obs_core_audio` | C | `audio_seam` |
| Audio buffering | `audio`, `buffered_ts`, `buffering_wait_ticks`, `total_buffering_ticks`, `max_buffering_ticks`, `fixed_buffer`, `monitoring_duplicating_source` | M | `audio_info_queries`, `audio_seam` |
| Audio monitoring | `monitors`, `monitoring_device_name`, `monitoring_device_id`, `monitoring_mix`, `mutexes_initialised` | R | none. Live C: `audio-monitoring/` |
| Registries of outputs, encoders, services | `first_output`, `first_encoder`, `first_service` | R, done (#7702): NULL in the hybrid | none |
| Registries of sources, canvases | `sources`, `public_sources`, `canvases`, `named_canvases`, `unnamed_index` | R | none |
| Audio source and display lists | `first_audio_source`, `first_display`, `main_canvas`, `valid` | M | `audio_seam`, `display_seam` |
| Render callbacks | `draw_callbacks`, `rendered_callbacks` | C | `main_render_callbacks_api` |
| Other lists | `tick_callbacks`, `sources_to_tick`, `protocols`, `private_data` | R | none |
| Locks that tests name | `task_mutex` (video and audio), `encoder_group_mutex`, `mixes_mutex`, `audio_sources_mutex`, `displays_mutex`, `draw_callbacks_mutex`, `canvases_mutex` | C | `audio_seam`, `main_render_callbacks_api` |
| Locks that only live C names | `sources_mutex`, `outputs_mutex`, `encoders_mutex`, `services_mutex`, `monitoring_mutex` | C until that C is ported, then R | none |

#### `obs_hotkey`, `obs_hotkey_pair`, `obs_hotkey_binding` (#7784)

`obs_hotkey` and `obs_hotkey_pair` share crash class #7741 (fixed in
`30959ea7e8`): releasing a scene item unregistered its visibility hotkey pair
before disconnecting the source's "rename" handler, so a rename on another
thread could still set the pair descriptions and write freed hotkeys (a
heap-use-after-free, and a double free on hybrid). No known crash class for
`obs_hotkey_binding`.

| Group | Fields | Class | C tests that decide it |
|---|---|---|---|
| `obs_hotkey` callback state | `pressed` | C | `hotkey_binding_press_steps`, `hotkey_press_steps` |
| `obs_hotkey` identity and callbacks | `id`, `name`, `description`, `func`, `data`, `registerer_type`, `registerer`, `pair_partner_id` | M | `hotkey_identity_getters`, `hotkey_object_getters`, `hotkey_binding_getters`, `hotkey_dispatch`, `hotkey_pair_steps` |
| `obs_hotkey` hash link | `hh` | R | none. Live C: `obs-hotkey.c.h` |
| `obs_hotkey_pair` latches | `pressed0`, `pressed1` | C | `hotkey_pair_steps` |
| `obs_hotkey_pair` identity and callbacks | `pair_id`, `id`, `func`, `data` | M | `hotkey_pair_steps`, `source_audio_hotkeys`, `source_mute_monitor_hotkeys`, `hotkey_unregister_entry` |
| `obs_hotkey_pair` hash link | `hh` | M | `hotkey_unregister_entry` |
| `obs_hotkey_binding` identity | `key`, `hotkey_id`, `hotkey` | M | `hotkey_binding_getters`, `hotkey_dispatch`, `hotkey_press_steps` |
| `obs_hotkey_binding` press state | `pressed` | C | `hotkey_binding_press_steps` |
| `obs_hotkey_binding` modifier latch | `modifiers_match` | C | `hotkey_press_steps` |

#### `obs_hotkeys_background`

`obs-nix-portal-shortcuts.c.h` is live C that writes most of these fields. No
known crash class.

| Group | Fields | Class | C tests that decide it |
|---|---|---|---|
| State and identity | `state`, `flags`, `error`, `app_id` | C | `hotkey_background_clear_shortcuts`, `hotkey_background_state`, `portal_shortcuts` |
| Portal callbacks | `shortcut_id`, `shortcut_trigger`, `wake`, `wake_data` | C | `hotkey_combination_background_id`, `hotkey_background_trigger`, `hotkey_background_control` |
| Pending work | `retry`, `configure` | C | `hotkey_background_control` |
| Shortcut list | `shortcuts` | C | `hotkey_background_clear_shortcuts`, `hotkey_background_enum`, `portal_shortcuts` |
| Shortcut entries | `combo`, `trigger`, `bound` (each `shortcuts` element) | C | `hotkey_background_clear_shortcuts`, `hotkey_background_enum` |
| Probe flag | `probe` | M | `hotkey_background_control` |

#### `obs_core_hotkeys`

No known crash class. `obs-hotkey.c.h` is the live owner;
`obs-nix-portal-shortcuts.c.h` and the platform files below write fields from
outside it.

| Group | Fields | Class | C tests that decide it |
|---|---|---|---|
| Lock | `mutex` | C | `portal_shortcuts`, `wayland_hotkeys`, `hotkey_binding_press_steps` |
| Hash tables | `hotkeys`, `hotkey_pairs` | C | `hotkey_dispatch`, `hotkey_unregister_entry` |
| Binding list | `bindings` | C | `hotkey_dispatch`, `hotkey_binding_press_steps`, `hotkey_press_steps` |
| Thread handle and events | `hotkey_thread`, `hotkey_thread_initialized`, `ready_event` | R | none |
| Stop event | `stop_event` | C | `portal_shortcuts`, `wayland_hotkeys` |
| Next ID | `next_id` | R | none. Live C: `obs-hotkey.c.h` |
| Next pair ID | `next_pair_id` | M | `hotkey_unregister_entry` |
| Name map | `name_map_init_token`, `name_map` | R | none |
| Host key order and poll hooks | `saved_volume_keys_swapped`, `poll_begin`, `poll_end` | C until `obs-nix.c.h` and `obs-nix-x11.c.h` are ported, then R | none |
| Platform context | `platform_context` | C until `obs-cocoa.m.h`, `obs-nix-x11.c.h`, `obs-nix-wayland.c.h`, `obs-windows-hotkeys-adapter.c.h` and `obs-windows-hotkeys.c.h` are ported, then R | none |
| Press controls | `thread_disable_press`, `strict_modifiers` | M | `hotkey_background_press`, `hotkey_binding_press_steps`, `hotkey_getters_characterization`, `hotkey_inject_entry`, `hotkey_pair_steps`, `hotkey_press_steps`, `portal_shortcuts`, `wayland_hotkeys` |
| Callback routing | `reroute_hotkeys`, `router_func`, `router_func_data` | M | `hotkey_dispatch`, `hotkey_binding_press_steps`, `hotkey_press_steps` |
| Signals | `signals` | M | `hotkey_background_press`, `hotkey_binding_press_steps`, `hotkey_getters_characterization`, `hotkey_load`, `hotkeys_background_status_changed`, `hotkey_pair_steps`, `hotkey_press_steps`, `portal_shortcuts`, `wayland_hotkeys` |
| Embedded background | `background` | C, not moved | `hotkey_background_clear_shortcuts`, `hotkey_background_control`, `portal_shortcuts` |
| Key translations | `translations` | M | `hotkey_key_translation` |
| Default descriptions | `mute`, `unmute`, `push_to_mute`, `push_to_talk`, `sceneitem_show`, `sceneitem_hide`, `monitor_on`, `monitor_off` | R | none |

#### `obs_module`, `obs_disabled_module`, `obs_module_path`

No known crash class. `obs-module-metadata-adapter.c.h` (live) reads the module
paths, library, metadata and callback fields. `obs_disabled_module` is named by
neither live C nor a C test, so all its fields, including its lists, are R.

| Group | Fields | Class | C tests that decide it |
|---|---|---|---|
| `obs_module` identity and state | `mod_name`, `loaded`, `module_type`, `next` | M | `create_disabled_module`, `module_post_load`, `module_lists_seam` |
| `obs_module` paths and metadata | `file`, `bin_path`, `data_path`, `module`, `metadata` | M | `create_disabled_module`, `module_metadata`, `module_load_metadata` |
| `obs_module` callbacks | `load`, `unload`, `post_load`, `set_locale`, `get_string`, `free_locale`, `ver`, `set_pointer`, `name`, `description`, `author` | M | `create_disabled_module`, `module_post_load`, `set_locale`, `module_metadata`, `module_locale_getters` |
| `obs_module` load state | `load_state` | C | `encoder_module`, `output_module`, `source_module`, `create_disabled_module` |
| `obs_module` lists | `sources`, `outputs`, `encoders`, `services` | C | `module_lists_seam`, `create_disabled_module`, `encoder_module`, `output_module` |
| `obs_disabled_module` fields | `mod_name`, `load_state`, `metadata`, `next`, `sources`, `outputs`, `encoders`, `services` | R | none |
| `obs_module_path` fields | `bin`, `data`, `type` | M | `module_lists_seam` |

#### `obs_core` module lists

No known crash class. `obs.c.h` manages these lists; `obs-service.c.h` and the
`obs-*-module-roots.c.h` files read them.

| Group | Fields | Class | C tests that decide it |
|---|---|---|---|
| Module heads | `first_module`, `first_disabled_module` | C | `module_lists_seam`, `module_post_load`, `set_locale` |
| Module path list | `module_paths` | C | `module_lists_seam` |
| Safe and disabled module lists | `safe_modules`, `disabled_modules` | C | `module_lists_seam` |

#### `obs_service`

No known crash class.

| Group | Fields | Class | C tests that decide it |
|---|---|---|---|
| Embedded structs | `context`, `info` | C, not moved | `service_state`, `service_info_accessors`, `service_handler_getters` |
| Info ID ownership | `owns_info_id` | R | none. Live C: `obs-service.c.h` |
| Lifecycle and output | `active`, `destroy`, `output` | M | `service_state`, `output_destroy` |

#### `obs_display`

No known crash class.

| Group | Fields | Class | C tests that decide it |
|---|---|---|---|
| Size and color | `cx`, `cy`, `next_cx`, `next_cy`, `background_color`, `update_color_space`, `enabled`, `swap`, `use_clear_workaround` | M | `display_lifecycle`, `display_render`, `display_seam`, `display_state`, `display_size` |
| List links | `next`, `prev_next` | M | `display_lifecycle`, `display_seam` |
| Callback list | `draw_callbacks` | C | `display_lifecycle`, `display_seam` |
| Locks | `draw_callbacks_mutex`, `draw_info_mutex` | C | `display_lifecycle`, `display_render`, `display_seam`, `display_size` |

## Python runs through uv

Every Python invocation in this repo goes through `uv run` (or `uvx` for a
tool pulled from a package), never bare `python` or `python3`: `uv run
python -m unittest ci/test_x.py`, `uv run tools/leaderboard/generate.py`,
`uv run --with pillow python docs/images/generate-logo-assets.py SOURCE`. This
covers shell scripts, `./lint`, `./unittest`, `local-gate.toml`, workflows and
composite actions (which set uv up with the `astral-sh/setup-uv` step already
pinned in `build-project.yaml`), CMake `COMMAND`s, docstring usage lines and
Markdown code. Standalone scripts start with `#!/usr/bin/env -S uv run
--script` (with PEP 723 inline metadata when they need packages); a
shebang naming a bare interpreter is not allowed.

`ci/test_uv_run.py` scans every tracked file and fails on a bare invocation.
Its small, commented allowlist covers only trees we do not own (`deps/`,
`plugins/`). Do not extend it to dodge the rule.

## Layout and naming

```text
Cargo.toml                    # workspace root, members = ["rust/*"]
rust-toolchain.toml           # pinned toolchain (required by soldr)
libobs/cmake/rust.cmake       # Corrosion import + whole-archive link into libobs
libobs/cmake/rust-exports.d/  # C ABI shim symbols to export (Windows /EXPORT:), one file per FFI module
libobs/cmake/rust-hidden.d/   # shims hidden from libobs, one file per FFI module
libobs/cmake/rust-hidden-base.txt # Rust internals and C glue hidden on every linker
libobs/cmake/rust-hidden.cmake # generates the ELF version script and macOS unexports list
rust/
  libobs-rust/                # the ONLY staticlib; re-exports every port's ffi
  tools/linux-validate/       # Docker harness for Tier 2 (not a crate)
  tools/tier2-validate/       # macOS/Windows Tier 2 (validate.sh, validate.ps1)
  obs-util/                   # ports of libobs/util/*
    src/bitstream.rs          # safe core (Tier 1 target)
    src/{path_extension,darray,array_serializer,crc32,utf8,lexer,text_lookup,dstr,bmem,cf_tokenizer}.rs # more safe cores
    src/ffi/bitstream.rs      # extern "C" shim, #[repr(C)] types (Tier 2)
    src/ffi/*.rs              # matching shims for the cores above
    src/platform/             # the only host-specific code (cfg_select!, unix/, windows/)
    tests/suite.rs            # the one obs-util test binary (Utilities category; see Test binary budget)
    tests/containers/main.rs  # a module of suite.rs, like config/, memory/, threading/, ...
    tests/containers/bitstream.rs        # Tier 1: 1:1 port of test/cmocka/test_bitstream.c
    tests/containers/bitstream_layout.rs # Tier 2: struct layout vs. C header
    tests/containers/bitstream_parity.rs # Tier 3: proptest vs. C oracle
  obs-graphics/               # ports of libobs/graphics/*
  obs-media-io/               # ports of libobs/media-io/*
  ../dylints/                 # repo Dylints run by ./lint (not workspace members)
  obs-c-oracle/               # dev-only: original C compiled with oracle_ prefix
    build.rs
    oracle/bitstream.c        # #define renames + #include of libobs/util/bitstream.c
    oracle/{path_extension,array_serializer,darray,crc32,utf8,lexer,text_lookup,dstr,dstr_libc,bmem,test_stubs,platform_conv_host,cf_tokenizer}.c
```

Port crates are plain `rlib`s. Only `libobs-rust` is a `staticlib`: each
staticlib embeds its own copy of `std`, so libobs must link exactly one. A new
port crate is added as a dependency of `libobs-rust` and re-exported there.

New libobs areas get their own crate under `rust/` named after the libobs
directory (`obs-util`, `obs-graphics`, `obs-media-io`, ...).

## Test binary budget

Minimize the number of Rust test executables that must be compiled and
linked. Use **one amalgamated test binary per category**. The inventory below
selects eight categories for the current workspace, including unit-test
harness coverage and integration tests. Eight is the result of this grouping,
not an allowance per crate. Prefer fewer when categories can share a harness
without losing meaningful separation.

The objective is fewer test compilation and link targets when building the
whole suite. The category binaries replace existing per-crate unit-test
harnesses and integration-test executables; they must not be added alongside
them. Moving only integration tests while leaving the same library unit-test
harnesses enabled does not complete consolidation. Production libraries
remain dependencies of the shared harnesses and retain their normal builds.
Do not compile an entire production source tree again through `include!` or `#[path]`
just to put its tests into an amalgamated binary: that would duplicate the
compilation we are trying to remove. The native build resolver is a narrow
exception: its small private helper and test share one source module with
the application harness, avoiding both a public test API and a second
compilation of the entire build engine.

| Category / selected binary | Existing suites and coverage to include |
| --- | --- |
| Utilities / `obs-util` library harness | All eight `obs-util` suites: config, containers, memory, platform, profiler, serializer, strings, threading; its inline platform tests; `obs-c-oracle/tests/oracle` oracle validation. |
| Core state / `obs-tests-core` | `obs-data/tests/data`, `obs-properties/tests/properties`, `obs-hotkey/tests/hotkey`, `obs-callback/tests/callback`, `obs-mcp/tests/mcp`, `obs-linux-pipewire/tests/linux_pipewire`, `obs-missing-files/tests/missing_files`, `obs-output/tests/output`, `obs-outputs/tests/outputs`, `obs-encoder/tests/encoder`, `obs-filters/tests/filters`, `obs-happy-eyeballs/tests/happy_eyeballs`, `obs-media-playback/tests/media_playback`, `obs-scene/tests/scene`, `obs-audio-monitoring/tests/audio_monitoring`, `obs-audio-controls/tests/audio_controls`, `obs-core/tests/obs_core`, `obs-source/tests/source`, and `obs-source-seam/tests/source_seam`. |
| Graphics / `obs-tests-graphics` | `obs-graphics/tests/linear`, `geometry`, and `shader`. |
| Media I/O / `obs-media-io` library harness | `obs-media-io/tests/audio`, `video`, and inline `video_output` tests. |
| Codecs and encoders / `obs-tests-codec` | `obs-codec/tests/codec` and `obs-nvenc/tests/nvenc`, including the NVENC plugin boundary coverage. |
| GPU status / `obs-tests-gpu` | `obs-gpu-status/tests/gpu_status`, including frontend adapter boundary coverage. |
| Preflight / `obs-tests-preflight` | `obs-preflight` CLI, FFI, and per-platform inline tests; `obs-preflight-ffi` boundary coverage. |
| Application / `obs-tests-app` | `obs-studio-rust/tests/cli`, including its CLI, JSON, and WebSocket client checks; `obs-build` native compilation contracts and private resolver check; feature-gated native libobs and `obs-sys` bundled contracts. Preserve the C++ OBS WebSocket plugin as required by AGENTS.md. |

Utilities and media use their library unit harness as the one category
executable. Their existing integration suites are modules in that harness,
so private unit tests retain access without extra binaries or exposed
internals. The other six categories use explicit integration targets.
`libobs-rust` remains the production aggregation library; its constituent
behavior belongs to the categories above. `obs-c-oracle` remains a shared
test dependency, not a separate executable. FFI adapters with no tests have
no empty harness. Fuzz targets, benchmarks, documentation tests, and unchanged
C compatibility executables retain their separate execution models.

Thread-safe cases run with libtest's normal parallelism. Serialize tests
sharing the profiler with their existing common lock. Tests that change
process-wide allocation counters, logging callbacks, or the working directory
must re-exec the same category executable with an exact test selector.
Pipe-spawning oracle checks also re-exec first: their C pipe-to-CLOEXEC
window must not overlap unrelated child spawns in this process.
File-replacement parity checks re-exec too: a concurrent Windows child can
inherit an open C stdio handle and prevent replacement after C closes it.
Crash probes also re-exec before forking, so they cannot inherit live pipe
handles from other tests. Do not serialize the whole suite or add another
compiled binary to obtain a clean process. Use `module_path!()` for exact
selectors so module regrouping cannot silently run zero child tests.
The application category retains `libobs-integration` and `bundled-native`
feature gates for expensive native contracts; these add cases to the same
executable, not new executables.

The preflight CLI parser lives in the safe engine's `cli` module, consumed
by its real executable and tested in the shared preflight suite. Its ABI
layout structs live in `ffi/types.rs`, consumed by the static C adapter and
the layout tests. Neither production source needs to be included a second
time in a test executable to retain those checks.

- Use the category map above to choose the shared test binary. A new test
  file, test tier, feature, or crate does not by itself justify another
  executable. Put cases in modules included by the component's harness.
- Keep every assertion, differential case, platform check, and required
  test tier. This policy reduces executable count, not test-case count.
- Avoid empty or duplicate library/binary test harnesses. Disable them with
  `test = false` only after their coverage is included in a shared harness.
- Count the harnesses Cargo actually builds for each supported platform,
  including automatically discovered targets. Report documentation tests
  and unchanged C compatibility executables separately; this Rust budget
  does not remove either kind of coverage.
- Any necessary split must identify a distinct component or technical
  isolation requirement and document why the existing categories cannot
  accommodate it. Do not split binaries just because tests live in different
  source files or crates.

`ci/test_binary_cap.py` discovers unit harnesses and integration targets from
manifests without requiring a Rust toolchain or compiling anything, including
implicit workspace path dependencies. It checks category ownership,
rejects duplicate and missing categories, and rejects any
extra unit or integration harness. Cargo metadata provides an independent
inventory check enforced by the lint lane on build hosts. The guard runs
through existing CI Python test discovery; `uv run ci/test_binary_cap.py --report` prints the inventory.

Use `soldr cargo test --workspace --locked` for the full suite. For focused
work, select the owning category, for example
`soldr cargo test -p obs-data --test obs-tests-core properties::` or
`soldr cargo test -p obs-util --lib tests::strings::`. A crate whose tests
belong to another category no longer has a separate executable. The fast
gate follows dev-dependencies too, so a change to that crate still selects
the category owner; `ci/test_rust_scope.py` guards these relationships.

Verify consolidation with Cargo's actual test target inventory and test
discovery before and after: all existing cases must still be discovered on
their supported platforms, and the old unit/integration targets must no
longer be built. Measure full-suite compilation and linking separately from
test execution. A smaller target count is the structural requirement; report
timing evidence before claiming a speed improvement.

## Test time

Decided on #2888. `ci/nextest.toml` gives every test a budget: nextest marks
it SLOW at 10 s and fails it at 30 s (`slow-timeout = { period = "10s",
terminate-after = 3 }`). The budget applies at the reduced parity level (PR,
merge queue, master push); the `full` level (local runs, nightly, release)
uses the `full` profile, which reports SLOW but times nothing out.

- A new test takes about 5 s or less in the CI debug build. Choose proptest
  cases so that every branch is reached and every reported mutant is killed,
  not as many as possible. A new test is not a reason for an exception.
- Proptest counts go through `obs_c_oracle::parity::cases(N)`; 2^32 sweeps
  through `obs_c_oracle::parity::sweep(range)`, and large fixed grids skip
  items with `obs_c_oracle::parity::keep(i)`. All three read
  `OBS_PARITY_CASES`: everything at `full`, a fixed tenth at `reduced`. Keep
  the edge values on every level, outside the sampled part.
- A test that needs more time gets a named `[[profile.default.overrides]]`
  entry whose comment gives the reason and cites #2888 or its own issue
  (`ci/test_nextest_budget.py`). The native build test (real compiles) is one.
- The budget covers nextest only. Tier 2 ctest and the `obs-c-oracle` benches
  are not under it.
- Test threads get 8 MB of stack from `RUST_MIN_STACK` in `.cargo/config.toml`
  (#7585, `ci/test_rust_test_stack.py`), through Cargo and nextest. glibc takes
  thread-local storage from the stack, and the `_Thread_local` oracle fixtures
  use more than 1 MB of it. A value that the caller sets wins. A test
  executable that is started directly does not read the workspace setting: it
  uses the `RUST_MIN_STACK` it inherits, or else Rust's default of 2 MB.
- Memory is reported, not capped: the PR's "Test cost" line (obs-worker §4)
  gives the longest run, the peak RSS over 20 to 50 runs and the test's own
  threads.

## Rules that apply everywhere

- Use `soldr cargo ...`, never bare `cargo`.
- The Rust toolchain is pinned in `rust-toolchain.toml` (unified with
  `dylints/*/rust-toolchain.toml`) to the dated nightly supported by the soldr
  version CI uses (`version:` of the `setup-soldr` step in
  `.github/workflows/build-project.yaml`), with `[workspace.metadata.soldr]
  allow_features = []` in `Cargo.toml` forbidding unstable `#![feature(...)]`
  in workspace crates while keeping `rust-version` at the two-component MSRV
  train (#6876, #6883). Never pin beyond what CI soldr's Forge + Dylint
  catalogue supports; bump the toolchain only after a soldr bump that supports
  it. The Tier 2 Docker image installs the same pinned version
  (`rust/tools/linux-validate/run.py`). `./lint` enforces this:
  `ci/test_toolchain.py` holds the expected channel (`SOLDR_SUPPORTED_RUST`)
  and fails if `rust-toolchain.toml`, any `dylints/*/rust-toolchain.toml`,
  `allow_features = []`, the MSRV, or any active Dockerfile/workflow pin
  differs.
- `soldr cargo clippy --all-targets -- -D warnings` and `soldr cargo fmt --check`
  must be clean.
- **Cargo feature sets** (#2056). `--workspace` runs unify features, so they
  build each crate only with the union of what its dependents enable (for
  example `obs-util/gio` always on). `./lint` also runs clippy for each entry
  of `FEATURE_SETS` in `ci/local_gate.py`, and `./unittest` runs the
  `FEATURE_TEST_SETS` tests. `./lint` fails when a workspace feature is not
  built both on and off by some clippy run. A new Cargo feature therefore
  needs a `FEATURE_SETS` entry, or a `FEATURE_SET_EXEMPT` entry that says
  why not and where it is checked instead.
- `unsafe` is allowed only in `src/ffi/` shims, in `obs-c-oracle`, and in the
  Tier 2/3 test files that call C ABI functions. Each `unsafe` block has a
  `// SAFETY:` comment. Every port crate denies the `unsafe_code` lint, so a
  safe core cannot use it: `allow` is written only where the C boundary is
  (the `ffi` module) and on the platform modules that must call the OS
  directly (`obs_util::platform::windows`, `obs-media-io`'s `platform::unix`,
  each saying why). Crates with no C boundary (`libobs-rust`,
  `obs-studio-rust`) `forbid` it outright. Keep it that way when adding a
  crate.
- **Platform boundary** (#323). Host-specific code lives only in the crate's
  `src/platform/` module and in `src/ffi/` (the exported symbol set itself
  differs per OS). `src/platform/mod.rs` is the crate's single host-selection
  site: one `cfg_select!` that declares the per-OS children
  (`platform/unix.rs`, `platform/windows/`, ...) and re-exports a neutral API
  (types, functions, `const` flags, or a capability macro such as
  `with_audio_thread_port!` for items that exist only on some hosts).
  Everywhere else in `rust/<crate>/src/`, host `#[cfg]`/`#[cfg_attr]`/`cfg!()`
  (`windows`, `unix`, `target_os`, `target_env`, `target_arch`, ...) and native
  paths (`std::os::{unix,windows,..}`, `libc::`, `windows_sys`) are errors.
  `dylints/ban_platform_cfg_outside_boundary` enforces this in `./lint`
  (`soldr cargo dylint --all -- --workspace --lib --bins`). It reads the
  source before cfg expansion, so code compiled out on Linux is checked too;
  that is what lets one Linux lint lane stand in for every OS. Out of scope:
  `obs-c-oracle`, `rust/tools`, and `tests/`. There is no allowlist: move the
  code into `platform/`, do not opt out.
- Do not add new GitHub Actions workflow files without explicit sign-off from
  the maintainer. Hook tests into existing workflows instead.
- Do not edit a public C header, an existing C test, or an exported function
  signature as part of a port. Changing the public API is a separate,
  explicitly approved decision with its own issue. The
  [retirement of C tests of private code](#retiring-c-tests-of-private-code)
  is already approved.
