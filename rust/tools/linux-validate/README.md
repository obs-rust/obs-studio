# Linux Tier 2 validation

`validate.sh` runs the unchanged cmocka suites against both the original
C libobs (`OFF`) and libobs with Rust implementations (`ON`). The default
local stage builds and tests both modes. CI splits the stages to reuse one
build artifact without compiling again in each test job.

## Local iteration

```sh
uv run --no-project rust/tools/linux-validate/run.py --mode ON \
  --targets test_ffmpeg_mux_process --only-tests '^test_ffmpeg_mux_process$' --repeat 2
```

Use `--mode OFF` for the C reference. Omit the flag to run OFF then ON.
Both entry points accept one `--mode` or a space-separated `OBS_TIER2_MODES`
list. Combining them or omitting a value fails before setup. The mode selects
the loader check and test runs, including repeats. The build still checks both
libraries, their exports, DeckLink and both NVENC loaders.

`--targets` limits compilation. Pair it with `--only-tests` to select matching
CTest cases. Repeats inherit that filter unless `--tests` supplies a separate
one. Each filter must match. Run without selectors for full coverage.

Outside CI, `run.py` sets the initial CTest job count from `nproc` inside
Docker. Set `OBS_CTEST_JOBS=1` to serialize or choose another job count.
The separate `OBS_TIER2_SERIAL_CPUS` schedule retains its own defaults.

The default per-checkout volume uses the [kept configure checks](../../../docs/ci-tooling.md#kept-tier-2-configure-reuse).
Only a matching input fingerprint and intact Ninja tree permit reuse. Changes
to test registrations in `test-graph.d` or `tests.d` force configure even if
their timestamps and the OBS version stay the same. Ninja
still checks regeneration and builds on every build invocation. Set
`OBS_TIER2_KEEP_CONFIGURE=0` to force configure or use `--clean` to start
over. A custom `OBS_TIER2_VOLUME` requires explicit opt-in with
`OBS_TIER2_KEEP_CONFIGURE=1`. Reserve that volume for one checkout because
all containers see the source at `/ro`. CI and direct shell calls retain
their existing defaults.

## Build and test contract

- `OBS_TIER2_STAGE=build`, `OBS_TIER2_MODES="OFF ON"`: build both
  implementations, compare exports, and pack the relocatable test tree in
  `OBS_TIER2_PACK`. Compiler objects and precompiled headers are excluded from the artifact.
- `OBS_TIER2_STAGE=test`: unpack that tree at `OBS_TIER2_BUILD`, install
  the runtime packages, and run CTest. This stage needs no Rust toolchain.
- CI runs two complete test jobs, one per mode, with
  `OBS_TIER2_MODES` set to `OFF` or `ON` and `OBS_CTEST_JOBS=8`.
  There is no shard filter. Failure in one mode does not cancel the other.
- The aggregate Tier 2 job and lane proof require the entire matrix to
  succeed. A single passing mode cannot establish implementation parity.

## Crashes

cmocka catches a signal itself, prints one line and leaves, so there is no core
file. The test stage preloads `crash-stack.c` into the tests: it prints the stack
first, then cmocka goes on as before. After a failed run `crash_stacks.py report`
prints each stack with function names, after the CTest output, as
`== crash: signal 11 in <program>, libraries from <libobs directory>`. The lines
have addresses only, no memory contents. To read a log again, run it where the
binaries are at the same path.

A test that runs out of time prints the stacks of all its threads before it is
killed: CTest (`test/cmocka/timeout-stacks.cmake`) and `serial-runner.py` send it
SIGUSR1 five seconds before, and the same library answers. The report starts with
`== timeout: out of time in <program>`. A wrapper script prints its own stack too,
and passes the signal on to the test. A thread that blocks the signal is only named.

## Test timing persistence

`OBS_TIER2_COST_DIR` supplies historical CTest costs for longest-first
ordering and receives refreshed `ctest-cost-OFF.txt` or
`ctest-cost-ON.txt` after testing. Each matrix runner uploads only its own
mode under a distinct `tier2-cost-<mode>` artifact. Hidden-file upload must
be enabled because the source directory is `.tier2-cost`.

Master combines the artifacts with `merge_costs.py`, validates that both
modes contain measured tests with `check-costs.py`, then saves the cache
for subsequent runs. Never save an empty cache as successful measurement.
The downloader may flatten a single matching artifact, while multiple
artifacts have named subdirectories; consumers must support both layouts.

For a scheduling change, verify real CI logs show both full suites and
compare their test counts to the prior revision. Report elapsed gate time
and summed runner time separately: concurrent modes reduce wall time but
repeat runner setup. Local shell-policy tests alone do not establish that
the matrix ran or that queue throughput improved.

## Running the RUN_SERIAL part beside the suite

CI gives the `RUN_SERIAL` tests their own runner (`OBS_CTEST_PART=serial`).
A local host has no second runner, so `OBS_TIER2_SERIAL_CPUS=<cpu list>`
gives them their own cores instead: the suite part runs `ctest -E` pinned to
the CPUs the variable leaves, while `serial-runner.py` runs each `RUN_SERIAL`
test as its own process on its own CPU pair, at the same time.
`tree.ctest-<mode>.log` and `tree.serial-<mode>.log` are both kept, and
either part failing fails the mode. Unset, the lane is unchanged; CI never
sets it, and it cannot be combined with `OBS_CTEST_PART` or
`OBS_CTEST_SHARD`. The `run.py` harness passes it into the container, so
`OBS_TIER2_SERIAL_CPUS=0-9 uv run --script rust/tools/linux-validate/run.py`
is the whole invocation on a 16-core host.
