#!/bin/bash
# Tier 2 validation (docs/rust-port/testing-policy.md), run inside the
# container built from ./Dockerfile; see run.sh. The explicit test build makes
# hybrid libobs and libobs-c-reference from shared unported objects. OFF loads
# the C reference; ON loads production hybrid libobs. Both export identical
# public symbols and run the unchanged tests. --repeat catches flakes.
set -euo pipefail

repeat=0
tests=
only_tests=
targets_csv=
selected_mode=
while [ $# -gt 0 ]; do
  case "$1" in
  --mode)
    if [ -n "$selected_mode" ] || [[ -v OBS_TIER2_MODES ]]; then
      echo "supply --mode only once and without OBS_TIER2_MODES" >&2
      exit 2
    fi
    case "${2:-}" in
    ON | OFF) selected_mode="$2" ;;
    *) echo "--mode needs ON or OFF" >&2; exit 2 ;;
    esac
    shift 2
    ;;
  --repeat)
    repeat="${2:-}"
    shift 2 || { echo "--repeat needs a count" >&2; exit 2; }
    ;;
  --tests | --only-tests)
    if [[ "${2:-}" == --* ]] || ! [[ "${2:-}" =~ [^[:space:]] ]]; then
      echo "$1 needs a nonblank regex" >&2
      exit 2
    fi
    if [ "$1" = --tests ]; then
      tests="$2"
    else
      only_tests="$2"
    fi
    shift 2
    ;;
  --targets)
    targets_csv="${2:-}"
    if [[ "$targets_csv" == --* ]] || ! [[ "$targets_csv" =~ ^[^,[:space:]]+(,[^,[:space:]]+)*$ ]]; then
      echo "--targets needs a comma-separated list of nonempty target names" >&2
      exit 2
    fi
    shift 2
    ;;
  *)
    echo "usage: validate.sh [--mode ON|OFF] [--repeat N] [--tests REGEX] [--targets T1,T2] [--only-tests REGEX]" >&2
    exit 2
    ;;
  esac
done
if ! [[ "$repeat" =~ ^[0-9]+$ ]]; then
  echo "--repeat must be a non-negative integer, got '$repeat'" >&2
  exit 2
fi
if [ -n "$tests" ] && [ "$repeat" -eq 0 ]; then
  echo "--tests only applies with --repeat" >&2
  exit 2
fi

# Keep repeated runs scoped to the requested tests unless --tests narrows them.
if [ "$repeat" -gt 0 ] && [ -z "$tests" ]; then
  tests="$only_tests"
fi

# OBS_TIER2_STAGE: all (default) builds once and tests each mode here. CI
# splits it (#937): one job runs "build" (checks, the C/Rust export
# comparison, and OBS_TIER2_PACK=<dir> tars the tree), then "test" jobs unpack
# the tree at the same path and run one OBS_CTEST_SHARD=<i>/<n> of one mode.
stage="${OBS_TIER2_STAGE:-all}"
case "$stage" in
all | build | test) ;;
*) echo "FAIL: OBS_TIER2_STAGE must be all, build or test, got '$stage'"; exit 2 ;;
esac
shard_args=()
if [ -n "${OBS_CTEST_SHARD:-}" ]; then
  shard_index=${OBS_CTEST_SHARD%/*}
  shard_count=${OBS_CTEST_SHARD#*/}
  if ! [[ "$shard_index" =~ ^[1-9][0-9]*$ && "$shard_count" =~ ^[1-9][0-9]*$ ]] || [ "$shard_index" -gt "$shard_count" ]; then
    echo "FAIL: OBS_CTEST_SHARD must be index/count with 1 <= index <= count" >&2
    exit 2
  fi
  shard_args=(-I "$shard_index,,$shard_count")
fi
# OBS_CTEST_PART: run every test (default), only the RUN_SERIAL ones
# ("serial") or all but those ("suite"). CI runs the two parts of a mode on
# separate runners, so the serial tests keep a runner to themselves without
# idling the other cores (#2071).
part="${OBS_CTEST_PART:-}"
case "$part" in
"" | suite | serial) ;;
*) echo "FAIL: OBS_CTEST_PART must be suite or serial, got '$part'"; exit 2 ;;
esac
if [ -n "$part" ] && [ -n "${OBS_CTEST_SHARD:-}" ]; then
  echo "FAIL: OBS_CTEST_PART and OBS_CTEST_SHARD cannot be combined" >&2
  exit 2
fi
# OBS_TIER2_SERIAL_CPUS=<cpu list>: run the RUN_SERIAL part beside the suite
# part, each on its own CPUs, instead of one after the other alone (#2773).
# CI keeps the separate runners of #2071/#2072; this is for a local host that
# has the cores but not a second runner. Unset, nothing changes.
serial_cpus="${OBS_TIER2_SERIAL_CPUS:-}"
# Parts and shards supply their own filters. The parallel serial runner
# bypasses mode_shard_args entirely, so it cannot honor --only-tests either.
if [ -n "$only_tests" ] && [ -n "$part${OBS_CTEST_SHARD:-}$serial_cpus" ]; then
  echo "FAIL: --only-tests cannot be combined with OBS_CTEST_PART, OBS_CTEST_SHARD or OBS_TIER2_SERIAL_CPUS" >&2
  exit 2
fi
isolated_schedule="${OBS_TIER2_ISOLATED_SCHEDULE:-}"
if [ -n "$isolated_schedule" ] && [ -z "$serial_cpus" ]; then
  echo "FAIL: OBS_TIER2_ISOLATED_SCHEDULE requires OBS_TIER2_SERIAL_CPUS" >&2
  exit 2
fi
if [ -n "$serial_cpus" ] && { [ -n "$part" ] || [ -n "${OBS_CTEST_SHARD:-}" ]; }; then
  echo "FAIL: OBS_TIER2_SERIAL_CPUS cannot be combined with OBS_CTEST_PART or OBS_CTEST_SHARD" >&2
  exit 2
fi
# Sets mode_shard_args to the part's tests of build tree $1, mode $2.
select_part() {
  local registry="$1/tier2-registry-$2.json" serial
  ctest --test-dir "$1" --show-only=json-v1 >"$registry"
  # OBS_CTEST_SERIAL_SHARD=<i>/<n>: the serial part's ith of n runners (#2072).
  # The serial runners also take the suite tests serial-companions.json
  # lists, which the suite part then excludes (#3021).
  serial=$(uv run --no-project "$SRC/rust/tools/linux-validate/serial-tests.py" "$registry" ${OBS_CTEST_SERIAL_SHARD:-} \
    --companions "$SRC/rust/tools/linux-validate/serial-companions.json")
  case "$part" in
  suite) mode_shard_args=(-E "$serial") ;;
  serial) mode_shard_args=(-R "$serial") ;;
  esac
}

# Reject whitespace before word splitting can silently skip both test runs.
modes="${OBS_TIER2_MODES:-OFF ON}"
if [[ -v OBS_TIER2_MODES && -z "$OBS_TIER2_MODES" ]] ||
  ! [[ "$modes" =~ ^[[:blank:]]*(OFF|ON)([[:blank:]]+(OFF|ON))*[[:blank:]]*$ ]]; then
  echo "FAIL: OBS_TIER2_MODES must list OFF and/or ON" >&2
  exit 2
fi
if [ -n "$selected_mode" ]; then modes="$selected_mode"; fi
if [ "${OBS_CTEST_JOBS:-}" = auto ]; then
  OBS_CTEST_JOBS=$(nproc)
fi

# Roots: the container paths run.sh sets up (/ro: the checkout, mounted
# read-only and built out of source; /build: every build output), unless
# OBS_TIER2_SRC names a checkout to build in place, as the CI job does on the
# runner (#966).
SRC="${OBS_TIER2_SRC:-/ro}"
BUILD="${OBS_TIER2_BUILD:-/build}"
EXPORTS="${OBS_TIER2_EXPORTS:-/exports}"
# git runs as root inside the container (Docker harness or CI's job
# container) on a checkout owned by another user; without this, CMake can't
# read the version tag ("dubious ownership").
git config --global --add safe.directory "$SRC"
mkdir -p "$BUILD"
# The build writes nothing into the source tree: run.sh initializes the
# submodules on the host, and a fixed build number keeps
# cmake/common/buildnumber.cmake from writing cmake/.CMakeBuildNumber.
build_number=(-DOBS_BUILD_NUMBER=1)

# The same environment in both harnesses (#982): the container gave the
# tests root, /root and no locale; the native runner its `runner` user, a
# lived-in HOME, C.UTF-8 and its own /usr/local/bin cmake. Pin what can be
# pinned here, give ctest a fresh HOME (the build keeps the real one, which
# holds rustup's and soldr's state), and print what's left to compare.
export LANG=C.UTF-8 LC_ALL=C.UTF-8 TZ=UTC
# OBS_TIER2_KEEP_PATH=1 keeps the caller's PATH: a host run in a Nix shell
# (rust/tools/sanitize/shell.nix) has its tools there, and NixOS's /usr/bin
# (envfs) would shadow them with a cmake that can't find its modules.
if [ -z "${OBS_TIER2_KEEP_PATH:-}" ]; then
  export PATH="/usr/bin:/bin:$PATH"
fi
test_home="$BUILD/test-home"
rm -rf "$test_home"
mkdir -p "$test_home"
test_env_pairs=(HOME="$test_home" XDG_CONFIG_HOME="$test_home/.config"
  XDG_DATA_HOME="$test_home/.local/share" XDG_CACHE_HOME="$test_home/.cache"
  # Eight test processes share the runner's CPUs; each software renderer must
  # not start another full-machine worker pool (#1634). Hardware drivers ignore it.
  LP_NUM_THREADS=1)
test_env=(env "${test_env_pairs[@]}")
echo "== environment: user=$(id -un) nproc=$(nproc) locale=$LC_ALL" \
  "cmake=$(cmake --version | head -1 | awk '{print $3}')" \
  "cc=$(cc --version | head -1)" "kernel=$(uname -r)"
# rustc as rust-toolchain.toml selects it, which is what Corrosion configures.
# Only building needs rustc (stale-build detection); the CI test shards
# run an unpacked tree without a Rust toolchain (#937).
rustc_version=
if [ "$stage" != test ]; then
  rustc_version=$(cd "$SRC" && rustc -V)
  # Configure needs these source trees; an unpacked test artifact does not.
  for sub in plugins/obs-browser plugins/obs-websocket; do
    if [ -z "$(ls -A "$SRC/$sub" 2>/dev/null)" ]; then
      [ -w "$SRC" ] || { echo "FAIL: submodule $sub is empty in the read-only checkout; run.sh initializes it"; exit 1; }
      git -C "$SRC" submodule update --init --depth 1 "$sub"
    fi
  done
fi
cd "$SRC"

# Compiler cache: zccache as the CMake compiler launcher keeps cold builds (a
# fresh clone or another worktree, whose mtimes differ, or a CI runner) from
# recompiling OBS. ZCCACHE_CACHE_DIR defaults to the build volume; run.sh
# points it at a host dir (OBS_ZCCACHE_DIR, which CI restores and saves with
# actions/cache) or the checkout's zccache volume. The daemon starts on the first
# compile; stop it on exit so its index is flushed to the cache dir.
# OBS_TIER2_LAUNCHER defaults to zccache only when unset; empty means no
# launcher (the many-core Dell bypasses the daemon's throughput bottleneck).
# On hosted runners ci/tier2_front_cache.py wraps this script, replaces the
# launcher, and prints the inputs behind backing-cache misses to the job log.
tier2_launcher="${OBS_TIER2_LAUNCHER-zccache}"
launcher_args=(-UCMAKE_C_COMPILER_LAUNCHER -UCMAKE_CXX_COMPILER_LAUNCHER)
if [ -n "$tier2_launcher" ]; then
  launcher_args=("-DCMAKE_C_COMPILER_LAUNCHER=$tier2_launcher" "-DCMAKE_CXX_COMPILER_LAUNCHER=$tier2_launcher")
else
  # Clear both a kept tree's cache entries and CMake's environment defaults.
  unset CMAKE_C_COMPILER_LAUNCHER CMAKE_CXX_COMPILER_LAUNCHER
fi
export ZCCACHE_CACHE_DIR="${ZCCACHE_CACHE_DIR:-$BUILD/zccache}"
if [ "$tier2_launcher" = zccache ]; then
  trap 'zccache stop >/dev/null 2>&1 || true' EXIT
fi

# Read the same canonical source sets as CMake and obs-build, then expand the
# selected ported groups into implementation object names. Scraping sources.cmake
# misses groups now that it imports the JSON manifest instead of listing them.
# The build below configures ENABLE_WAYLAND=ON (as cmake/linux/defaults.cmake
# defaults it), so the Wayland ported groups -- hotkey state, and the portal
# shortcut ids and sets with GIO -- are built and belong in the exclusion list;
# an opt-out here would silently skip the Wayland host TUs again (#2890).
ported_objs=$(uv run --no-project python "$SRC/rust/tools/ported_sources.py" --root "$SRC" --host linux)

if [ "$(wc -w <<<"$ported_objs")" -lt 20 ]; then
  echo "FAIL: derived only $(wc -w <<<"$ported_objs") ported objects from libobs/build/source-sets.d/"
  exit 1
fi
echo "== ported C objects excluded from production libobs: $(wc -w <<<"$ported_objs")"

build="$BUILD/tree"
rust_libdir="$build/libobs"
c_libdir="$build/libobs-c-reference"

if [ "$stage" = test ]; then
  [ -f "$build/CTestTestfile.cmake" ] || { echo "FAIL: no build tree at $build for OBS_TIER2_STAGE=test"; exit 1; }
else
  uv run --script "$SRC/rust/tools/linux-validate/stale_build.py" "$build" "$rustc_version" "$SRC"
  echo "== configure + build (libobs and libobs-c-reference)"
  # Kept-tree configure: invalidate any stamp before an opted-out configure, even
  # if CMake fails before writing a new graph.
  tier2_configure() {
    if [ "${OBS_TIER2_KEEP_CONFIGURE:-}" = 1 ] || [ -f "$build/.tier2-configure.json" ]; then
      OBS_TIER2_RUSTC_VERSION="$rustc_version" uv run --no-project "$SRC/ci/tier2_configure.py" "$build" -- cmake "$@"
    else
      cmake "$@"
    fi
  }
  # RUNPATH whatever the toolchain's default: the loader searches a DT_RPATH
  # before LD_LIBRARY_PATH, which would keep mode ON from putting
  # libobs-c-reference in front of the libobs the tests link.
  # Use lld (from PATH or bundled in rustc's gcc-ld dir) when available (#6580):
  # lld links all 1,300+ cmocka binaries ~7-8x faster than GNU ld.bfd and needs
  # --undefined-version for rust-exports.map's Windows-only names (never passed
  # to GNU ld.bfd, which rejects it).
  tier2_linker_mode="${OBS_TIER2_LINKER:-auto}"
  case "$tier2_linker_mode" in
  auto | lld | default | bfd) ;;
  *) echo "FAIL: OBS_TIER2_LINKER must be auto, lld, default, or bfd, got '$tier2_linker_mode'" >&2; exit 2 ;;
  esac
  tier2_link_common="-Wl,--enable-new-dtags"
  if [ "$tier2_linker_mode" = auto ] || [ "$tier2_linker_mode" = lld ]; then
    tier2_lld_b_flag=""
    tier2_lld_found=0
    if command -v ld.lld >/dev/null 2>&1; then
      tier2_lld_found=1
    elif command -v rustc >/dev/null 2>&1; then
      tier2_rustc_sysroot=$(cd "$SRC" && rustc --print sysroot 2>/dev/null || true)
      if [ -n "$tier2_rustc_sysroot" ]; then
        for tier2_lld_cand in "$tier2_rustc_sysroot"/lib/rustlib/*/bin/gcc-ld/ld.lld; do
          if [ -x "$tier2_lld_cand" ]; then
            tier2_lld_b_flag="-B$(dirname "$tier2_lld_cand")"
            tier2_lld_found=1
            break
          fi
        done
      fi
    fi
    if [ "$tier2_lld_found" -eq 1 ]; then
      tier2_link_common="$tier2_link_common${tier2_lld_b_flag:+ $tier2_lld_b_flag} -fuse-ld=lld -Wl,--undefined-version"
    elif [ "$tier2_linker_mode" = lld ]; then
      echo "FAIL: OBS_TIER2_LINKER=lld requested, but ld.lld was not found on PATH or in rustc sysroot" >&2
      exit 2
    fi
  fi
  tier2_linker_flags=(
    "-DCMAKE_EXE_LINKER_FLAGS=$tier2_link_common"
    "-DCMAKE_SHARED_LINKER_FLAGS=$tier2_link_common"
    "-DCMAKE_MODULE_LINKER_FLAGS=$tier2_link_common"
  )
  # Line-table debuginfo (-g1) for Tier 2 RelWithDebInfo matches sanitize.py
  # (#3457, #6580): preserves file:line backtraces for per-target ASan/UBSan
  # while cutting object/binary/artifact sizes by ~40-55%. Shipping
  # RelWithDebInfo builds never run validate.sh and stay untouched.
  tier2_debug_info="${OBS_TIER2_DEBUG_INFO:-g1}"
  case "$tier2_debug_info" in
  g1)
    tier2_debug_flags=(
      "-DCMAKE_C_FLAGS_RELWITHDEBINFO=-O2 -g1 -DNDEBUG"
      "-DCMAKE_CXX_FLAGS_RELWITHDEBINFO=-O2 -g1 -DNDEBUG"
    )
    ;;
  full)
    tier2_debug_flags=(-UCMAKE_C_FLAGS_RELWITHDEBINFO -UCMAKE_CXX_FLAGS_RELWITHDEBINFO)
    ;;
  *) echo "FAIL: OBS_TIER2_DEBUG_INFO must be g1 or full, got '$tier2_debug_info'" >&2; exit 2 ;;
  esac
  tier2_rust_profile="${OBS_RUST_PROFILE:-tier2}"
  case "$tier2_rust_profile" in
  tier2 | release) ;;
  *) echo "FAIL: OBS_RUST_PROFILE must be tier2 or release, got '$tier2_rust_profile'" >&2; exit 2 ;;
  esac
  # A Ninja link pool sized from memory: unpooled, 66 concurrent ld.lld links
  # of the static Rust test binaries OOM-killed the Dell slots (#6125).
  # Passed through tier2_configure, so a kept tree re-configures when it changes.
  # The same memory sizes CARGO_BUILD_JOBS for the build below only: unpinned
  # (#6094), cargo ran nproc rustc processes beside the C compiles.
  read -r link_jobs cargo_jobs < <(uv run --no-project "$SRC"/rust/tools/linux-validate/link_jobs.py)
  tier2_configure -S "$SRC" -B "$build" -G Ninja \
    "-DCMAKE_JOB_POOLS=link=$link_jobs" -DCMAKE_JOB_POOL_LINK=link \
    -DCMAKE_BUILD_TYPE=RelWithDebInfo -DOBS_RELWITHDEBINFO_IPO=OFF \
    "${tier2_debug_flags[@]}" \
    "-DOBS_RUST_PROFILE=$tier2_rust_profile" \
    -DENABLE_UNIT_TESTS=ON -DOBS_TEST_TIMEOUT_STACKS=ON -DOBS_BUILD_C_REFERENCE=ON -DOBS_LIBOBS_BACKEND=HYBRID \
    "${launcher_args[@]}" \
    -DOBS_LIBOBS_MODULE_CACHE= -DCMAKE_EXPORT_COMPILE_COMMANDS=ON \
    ${OBS_EXTRA_CFLAGS:+"-DCMAKE_C_FLAGS=$OBS_EXTRA_CFLAGS" "-DCMAKE_CXX_FLAGS=$OBS_EXTRA_CFLAGS"} \
    "${tier2_linker_flags[@]}" \
    ${OBS_EXTRA_CMAKE_ARGS:-} \
    -DENABLE_FRONTEND=OFF -DENABLE_SCRIPTING=ON -DENABLE_BROWSER=OFF \
    -DENABLE_WEBSOCKET=OFF -DENABLE_AJA=OFF -DENABLE_WEBRTC=OFF \
    -DENABLE_NVENC=ON -DENABLE_QSV11=OFF -DENABLE_VST=OFF -DENABLE_WAYLAND=ON \
    ${OBS_VERSION_OVERRIDE:+"-DOBS_VERSION_OVERRIDE=$OBS_VERSION_OVERRIDE"} "${build_number[@]}" \
    >"$build.configure.log" 2>&1 || { tail -40 "$build.configure.log"; exit 1; }
  # -k 0: keep going after a failed target, so one run reports every compile
  # error (a warning ratchet otherwise took a round trip per file; #634).
  # A compile the zccache launcher itself fails exits 125 with no compiler
  # output: every in-flight compile failed at once when its daemon died (master
  # run 39002068564). A request the daemon accepted and then lost under load
  # exits 1 instead, with only "zccache[err][R]: daemon response failure"
  # (runs 39376294047, 39380784311): zccache keeps that exit 1 by design
  # (wrap/ipc/lost_request.rs) and leaves the replay to the build tool.
  # Restart the daemon and rebuild once; ninja redoes only the failed edges,
  # and a real compile error fails the second time too.
  # The libobs lib-module cache (#3262, #3264): restore the modules whose
  # key is unchanged and import them instead of compiling. Opt-in; the
  # configure above clears the variable, so a kept tree never reuses old hits.
  if [ -n "${OBS_LIBOBS_MODULE_CACHE_DIR:-}" ]; then
    echo "== libobs module cache: restore"
    uv run --script "$SRC/ci/libobs_modules.py" restore --build "$build" --cache "$OBS_LIBOBS_MODULE_CACHE_DIR"
    cmake -B "$build" -DOBS_LIBOBS_MODULE_CACHE="$build/libobs-modcache" \
      >>"$build.configure.log" 2>&1 || { tail -40 "$build.configure.log"; exit 1; }
  fi
  tier2_targets=(libobs libobs-c-reference cmocka-tests decklink obs-nvenc obs-nvenc-c-reference)
  if [ -n "${targets_csv:-}" ]; then
    IFS=',' read -r -a extra_targets <<<"$targets_csv"
    # The post-build checks inspect both loaders and DeckLink. The mode
    # check uses test_bitstream to verify which libobs CTest will load.
    tier2_targets=(libobs libobs-c-reference decklink obs-nvenc obs-nvenc-c-reference test_bitstream "${extra_targets[@]}")
  fi
  uv run --script "$SRC/rust/tools/linux-validate/drop_depless_objects.py" "$build"
  if ! CARGO_BUILD_JOBS="$cargo_jobs" cmake --build "$build" --target "${tier2_targets[@]}" -- -k 0 >"$build.build.log" 2>&1; then
    # Ninja colors its log (\e[31mFAILED: ...), so strip the escapes first.
    launcher_failed=$(sed 's/\x1b\[[0-9;]*m//g' "$build.build.log" | grep -c '^FAILED: \[code=125\]' || true)
    # A lost request ("daemon response failure") and a connection the daemon
    # reset mid-compile ("broken connection to daemon", #3346) both exit 1.
    lost_requests=$(grep -cE '^zccache\[err\]\[R\]: (daemon response failure|broken connection to daemon)' "$build.build.log" || true)
    if { [ "${OBS_TIER2_LAUNCHER-zccache}" = zccache ] || [ "${CCACHE_PREFIX:-}" = zccache ]; } && { [ "$launcher_failed" -gt 0 ] || [ "$lost_requests" -gt 0 ]; }; then
      echo "== zccache launcher failures: $launcher_failed exit 125, $lost_requests requests the daemon lost; restarting it and rebuilding once"
      # Keep the original cause: the retry can report only a recovery cooldown.
      cp "$build.build.log" "$build.build-first-failure.log"
      uv run --no-project "$SRC"/rust/tools/linux-validate/build_errors.py "$build.build-first-failure.log"
      echo "== zccache status before recovery"
      timeout --kill-after=2s 5s zccache status 2>&1 | head -60 || true
      echo "== zccache stop for recovery"
      zccache stop 2>&1 | head -40 || true
      # zccache keeps the cache root in its recovery cool-down after stop and
      # then refuses to compile, even with ZCCACHE_DISABLE=1 (#3391): clear the
      # cool-down marker and the dead daemon's record (as ci/docker_task.py
      # does, #3383) so the retry starts a fresh daemon.
      for cooldown in "${ZCCACHE_CACHE_DIR:-/nonexistent}"/v*/daemon-*.lock.spawn-failed \
        "${ZCCACHE_CACHE_DIR:-/nonexistent}"/v*/daemon.running-process.json; do
        if [ -e "$cooldown" ]; then rm -f -- "$cooldown"; fi
      done
      # Status only probes a running daemon. Start it explicitly after stop
      # and keep the uncached fallback if startup or the health check fails.
      daemon_unavailable=0
      if timeout --kill-after=2s 5s zccache start >"$build.zccache-reprobe.log" 2>&1 &&
        timeout --kill-after=2s 5s zccache status >>"$build.zccache-reprobe.log" 2>&1; then
        echo "== zccache re-probe: ok"
      else
        probe_status=$?
        echo "== zccache re-probe: unavailable (exit $probe_status)"
        echo "::warning::zccache daemon unavailable; the single recovery build will compile without caching"
        daemon_unavailable=1
        if [ -n "${GITHUB_OUTPUT:-}" ]; then
          echo 'cache-healthy=false' >>"$GITHUB_OUTPUT"
        fi
      fi
      # Later MCP plugin builds run in a child shell too: keep the bypass
      # in this validation process when the daemon cannot be recovered.
      if [ "$daemon_unavailable" = 1 ]; then export ZCCACHE_DISABLE=1; fi
      CARGO_BUILD_JOBS="$cargo_jobs" cmake --build "$build" --target "${tier2_targets[@]}" -- -k 0 >"$build.build.log" 2>&1 ||
        { uv run --no-project "$SRC"/rust/tools/linux-validate/build_errors.py "$build.build.log"; exit 1; }
    else
      uv run --no-project "$SRC"/rust/tools/linux-validate/build_errors.py "$build.build.log"
      exit 1
    fi
  fi
  # Hashing and packing the modules takes 33-56 s: skipped where nothing saves
  # the result (CI sets OBS_LIBOBS_MODULE_CACHE_STORE=0 on PRs).
  if [ -n "${OBS_LIBOBS_MODULE_CACHE_DIR:-}" ]; then
    if [ "${OBS_LIBOBS_MODULE_CACHE_STORE:-1}" != 0 ]; then
      echo "== libobs module cache: store"
      uv run --script "$SRC/ci/libobs_modules.py" store --prune --build "$build" --cache "$OBS_LIBOBS_MODULE_CACHE_DIR"
    fi
  fi
  if [ -n "${OBS_EXTRA_CFLAGS:-}" ]; then
    # Measuring extra flags: show what they report (#516).
    echo "== warnings"
    grep -E ': warning: ' "$build.build.log" | sort -u || true
  fi

  # Through the libobs.so link this build wrote: the /build volume persists,
  # so an older libobs.so.* (another SONAME) can still sit beside it.
  [ -e "$rust_libdir/libobs.so" ] || { echo "FAIL: libobs-c-reference was not built"; exit 1; }
  c_lib=$(realpath "$c_libdir/libobs.so")
  rust_lib=$(realpath "$rust_libdir/libobs.so")
  soname() { readelf -d "$1" | sed -nE 's/.*\(SONAME\).*\[(.*)\]/\1/p'; }
  if [ "$(soname "$c_lib")" != "$(soname "$rust_lib")" ]; then
    echo "FAIL: libobs-c-reference's SONAME $(soname "$rust_lib") is not libobs's $(soname "$c_lib")"
    exit 1
  fi
  nm -D --defined-only "$c_lib" | awk '{print $3}' | sort >"$BUILD/exports-OFF.txt"
  nm -D --defined-only "$rust_lib" | awk '{print $3}' | sort >"$BUILD/exports-ON.txt"
  # $EXPORTS: run.sh mounts OBS_TIER2_EXPORTS_DIR there, or the CI job names a
  # runner dir with OBS_TIER2_EXPORTS, so a job can hand the lists on.
  if [ -d "$EXPORTS" ]; then
    cp "$BUILD/exports-OFF.txt" "$BUILD/exports-ON.txt" "$EXPORTS/"
  fi
  echo "== libobs exported symbols, C vs Rust"
  diff "$BUILD/exports-OFF.txt" "$BUILD/exports-ON.txt"
  echo "IDENTICAL ($(wc -l <"$BUILD/exports-ON.txt") symbols)"

  # Query the current Ninja build graph, not the filesystem: the /build volume
  # persists across runs, so a stale .o from an older checkout would linger.
  # ported_proof.py holds the predicate (own object, unity group, or CMake
  # Unity batch) and reads each target's lists once. Its shell predecessor
  # spawned a grep per object per group: 176 s for 469 objects on the Dell
  # (#4954), after loading the graph per object had cost 59 s for 176 (#3046).
  # shellcheck disable=SC2086 # one object per word
  uv run --no-project python "$SRC/rust/tools/linux-validate/ported_proof.py" --build "$build" --src "$SRC" ported $ported_objs
  plugin=$(find "$build" -name 'decklink.so' | head -1)
  echo "== decklink.so imports:"
  nm -D --undefined-only "$plugin" | grep bitstream_reader

  # Issue #645: obs-nvenc uses cuda-load.c, its never-installed twin
  # obs-nvenc-c-reference cuda-load-rust.c (#592, #1065). Both must link.
  for target in obs-nvenc obs-nvenc-c-reference; do
    # Each loader is a unity group of its own (BUILD.md).
    if [ "$target" = obs-nvenc ]; then want=cuda-load-rust not=cuda-load; else want=cuda-load not=cuda-load-rust; fi
    if ! uv run --no-project python "$SRC/rust/tools/linux-validate/ported_proof.py" --build "$build" --src "$SRC" compiles "$target" - "build/obs-nvenc.$want+.h.c.o" ||
      uv run --no-project python "$SRC/rust/tools/linux-validate/ported_proof.py" --build "$build" --src "$SRC" compiles "$target" - "build/obs-nvenc.$not+.h.c.o"; then
      echo "FAIL: $target must compile $want and not $not"
      exit 1
    fi
  done
  [ -n "$(find "$build/plugins" -name 'obs-nvenc.so' | head -1)" ] || { echo "FAIL: obs-nvenc.so was not built"; exit 1; }
  [ -f "$build/obs-nvenc-c-reference/obs-nvenc.so" ] || { echo "FAIL: obs-nvenc-c-reference was not built"; exit 1; }
  echo "== obs-nvenc.so built with cuda-load-rust.c.h, obs-nvenc-c-reference with cuda-load.c.h"

  # OBS_TIER2_MCP=1: also run the obs-mcp cases of obs-tests-app that need the
  # native libobs and its plugins (#3319); CI sets it on the build job.
  if [ -n "${OBS_TIER2_MCP:-}" ]; then
    bash "$SRC/rust/tools/linux-validate/mcp-tests.sh" "$build" "$SRC"
  fi

  # OBS_TIER2_SHARDS=<n>: plan n shards per mode by recorded test duration
  # (ctest-cost-<mode>.txt in the zccache dir, #931) into the tree (#1048).
  if [ -n "${OBS_TIER2_SHARDS:-}" ]; then
    names="$BUILD/tier2-names.txt"
    ctest --test-dir "$build" -N | sed -nE 's/^ *Test +#[0-9]+: +([^ ]+)$/\1/p' >"$names"
    for mode in $modes; do
      costs="${OBS_TIER2_COST_DIR:-${ZCCACHE_CACHE_DIR:-}}/ctest-cost-$mode.txt"
      [ -s "$costs" ] || costs=/dev/null
      echo "== [$mode] shard plan ($(wc -l <"$names") tests, costs from ${costs})"
      uv run --script "$SRC/rust/tools/linux-validate/shard-plan.py" "$costs" "$names" "$OBS_TIER2_SHARDS" "$build/tier2-shards/$mode"
    done
  fi

  if [ -n "${OBS_TIER2_PACK:-}" ]; then
    # What ctest needs at the same path on a test runner: binaries, libs,
    # plugins, CTestTestfile.cmake. Objects, archives, precompiled headers and
    # cargo's target dir are build inputs only.
    uv run --no-project "$SRC/ci/tier2_pack.py" "$BUILD" "$OBS_TIER2_PACK"
  fi
fi

if [ "$stage" != build ]; then
  # A test that ends with a signal prints its stack (#7674).
  crash_stack="$BUILD/crash-stack.so"
  uv run --no-project "$SRC/rust/tools/linux-validate/crash_stacks.py" build "$crash_stack"
  for mode in $modes; do
    # Select the reference or production library through LD_LIBRARY_PATH.
    # The tests' RUNPATH yields to it. Check it on
    # one test binary, so a silent fallback to the C library fails here.
    mode_env=("${test_env[@]}")
    want_dir="$c_libdir"
    if [ "$mode" = ON ]; then want_dir="$rust_libdir"; fi
    mode_env+=(LD_LIBRARY_PATH="$want_dir${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}")
    probe=$(find "$build/test/cmocka" -maxdepth 1 -type f -name 'test_bitstream' | head -1)
    resolved=$("${mode_env[@]}" ldd "$probe" | awk '$1 ~ /^libobs\.so/ {print $3}')
    if [ "$(dirname "$(realpath "$resolved")")" != "$(realpath "$want_dir")" ]; then
      echo "FAIL: [$mode] tests load libobs from $resolved, expected $want_dir"
      exit 1
    fi
    echo "== [$mode] tests load $resolved"
    mode_env+=(LD_PRELOAD="$crash_stack")

    # ctest starts the longest tests first only when it knows their past run
    # times (Testing/Temporary/CTestCostData.txt). A fresh CI container has
    # none, so the 83 s test_deinterlace_2x_field_order could start last; carry
    # the file per mode in OBS_TIER2_COST_DIR (default: the zccache directory,
    # #931); CI shards upload it and master merges it back (#930).
    cost_dir="${OBS_TIER2_COST_DIR:-${ZCCACHE_CACHE_DIR:-}}"
    cost_file="$build/Testing/Temporary/CTestCostData.txt"
    cost_cache=
    rm -f "$cost_file"
    if [ -n "$cost_dir" ]; then
      mkdir -p "$cost_dir"
      cost_cache="$cost_dir/ctest-cost-$mode.txt"
      if [ -s "$cost_cache" ]; then
        mkdir -p "${cost_file%/*}"
        cp "$cost_cache" "$cost_file"
      fi
    fi

    # A shard runs the build job's duration-balanced test list when the tree
    # carries one (#1048), else ctest -I striping.
    mode_shard_args=("${shard_args[@]}")
    plan="$build/tier2-shards/$mode/${shard_index:-}-of-${shard_count:-}.regex"
    if [ -n "${OBS_CTEST_SHARD:-}" ]; then
      if [ ! -s "$plan" ]; then
        echo "FAIL: missing Tier 2 shard plan: $plan" >&2
        exit 1
      fi
      # Verify the union against this runner's actual CTest registry, not just
      # the build job's names file. Never silently fall back to striped tests.
      registry="$build/tier2-registry-$mode.json"
      ctest --test-dir "$build" --show-only=json-v1 >"$registry"
      uv run "$SRC/rust/tools/linux-validate/check-plan.py" "$registry" "$build/tier2-shards/$mode" "$shard_count"
      mode_shard_args=(-R "$(cat "$plan")")
    fi

    [ -z "$part" ] || select_part "$build" "$mode"
    echo "== [$mode] ctest${OBS_CTEST_SHARD:+ shard $OBS_CTEST_SHARD}${part:+ ($part)}"
    # xvfb-run gives display tests an X server; the PipeWire tests start their
    # own private PipeWire daemon and D-Bus bus (#776).
    # Tests share this display. Do not reset it when its last client exits:
    # another test can be opening its hotkey connection at that boundary.
    xvfb_args=(-a '--server-args=-screen 0 1280x1024x24 -noreset')
    ctest_status=0
    serial_status=0
    known_flaky=(uv run --no-project "$SRC/rust/tools/linux-validate/known_flaky.py"
      --registry "$SRC/test/cmocka/known-flaky.txt" --build "$build" --mode "$mode" --)
    if [ -n "${only_tests:-}" ]; then
      mode_shard_args+=(--no-tests=error -R "$only_tests")
    fi
    if [ -n "$serial_cpus" ]; then
      # Both parts at the same time, each on its own CPUs (#2773): the suite
      # part pinned to what OBS_TIER2_SERIAL_CPUS leaves, the RUN_SERIAL tests
      # as one process per CPU pair. serial-runner.py has no ctest of its own,
      # so CTestCostData.txt keeps a single writer. Both logs are kept and
      # either part failing fails the mode.
      registry="$build/tier2-registry-$mode.json"
      ctest --test-dir "$build" --show-only=json-v1 >"$registry"
      serial_schedule_args=()
      if [ -n "$isolated_schedule" ]; then
        serial_regex=$(uv run --no-project "$SRC"/rust/tools/linux-validate/serial-runner.py select "$registry" "$isolated_schedule")
        serial_schedule_args=(--schedule "$isolated_schedule")
      else
        serial_regex=$(uv run --no-project "$SRC"/rust/tools/linux-validate/serial-tests.py "$registry")
      fi
      suite_cpu_list=$(uv run --no-project "$SRC"/rust/tools/linux-validate/serial-runner.py suite-cpus --serial "$serial_cpus")
      serial_env_args=()
      for name_value in "${test_env_pairs[@]}" "LD_LIBRARY_PATH=$want_dir${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"; do
        serial_env_args+=(--env "$name_value")
      done
      serial_env_args+=(--env "LD_PRELOAD=$crash_stack")
      echo "== [$mode] ctest (suite on CPUs $suite_cpu_list) beside the RUN_SERIAL part (CPUs $serial_cpus)"
      "${known_flaky[@]}" uv run --no-project "$SRC"/rust/tools/linux-validate/serial-runner.py pin --cpus "$suite_cpu_list" \
        "${serial_env_args[@]}" -- \
        xvfb-run "${xvfb_args[@]}" ctest --test-dir "$build" --output-on-failure -j "${OBS_CTEST_JOBS:-1}" \
        -E "$serial_regex" >"$build.ctest-$mode.log" 2>&1 &
      suite_pid=$!
      # One test per display, so xvfb-run -a (free display, its default
      # 1280x1024x24 screen) is all the serial part needs; -noreset only
      # matters when several tests share one display, as in the suite part.
      uv run --no-project "$SRC"/rust/tools/linux-validate/serial-runner.py run "$registry" \
        --cpus "$serial_cpus" --log-dir "$build/serial-$mode" --xvfb=-a \
        "${serial_schedule_args[@]}" "${serial_env_args[@]}" >"$build.serial-$mode.log" 2>&1 &
      serial_pid=$!
      wait "$suite_pid" || ctest_status=$?
      wait "$serial_pid" || serial_status=$?
      if [ -n "$isolated_schedule" ]; then
        cat "$build.ctest-$mode.log"
      fi
      cat "$build.serial-$mode.log"
      [ "$serial_status" -eq 0 ] || echo "FAIL: [$mode] the RUN_SERIAL part failed, see $build.serial-$mode.log"
    else
      "${known_flaky[@]}" "${mode_env[@]}" xvfb-run "${xvfb_args[@]}" ctest --test-dir "$build" --output-on-failure -j "${OBS_CTEST_JOBS:-1}" "${mode_shard_args[@]}" 2>&1 | tee "$build.ctest-$mode.log" ||
        ctest_status=$?
    fi
    if [ "$ctest_status" -ne 0 ] || [ "$serial_status" -ne 0 ]; then
      crash_logs=("$build.ctest-$mode.log")
      if [ -n "$serial_cpus" ]; then crash_logs+=("$build.serial-$mode.log"); fi
      uv run --no-project "$SRC/rust/tools/linux-validate/crash_stacks.py" report "${crash_logs[@]}"
    fi
    # Keep the timings even when a test failed: they are still right.
    if [ -n "$cost_cache" ] && [ -s "$cost_file" ]; then
      cp "$cost_file" "$cost_cache"
    fi
    [ "$serial_status" -eq 0 ] || exit "$serial_status"
    [ "$ctest_status" -eq 0 ] || exit "$ctest_status"
    # A PipeWire test that skips for lack of a daemon is a hole, not a pass (#776).
    uv run --no-project "$SRC"/rust/tools/linux-validate/check_skips.py "$build.ctest-$mode.log"

    if [ "$repeat" -gt 0 ]; then
      echo "== [$mode] ctest --repeat until-fail:$repeat${tests:+ -R $tests}"
      "${mode_env[@]}" xvfb-run "${xvfb_args[@]}" ctest --test-dir "$build" --output-on-failure \
        --repeat "until-fail:$repeat" ${tests:+--no-tests=error -R "$tests"}
    fi
  done
fi

if [ "$stage" = test ] || [ -n "$targets_csv" ] || [ -n "$only_tests" ]; then
  exit 0
fi

# Issue #80: panic=abort is set only for [profile.release], so
# libobs-c-reference must link the release-profile staticlib even for Debug
# builds; a dev-profile (panic=unwind) archive would let a shim panic unwind
# across the C ABI. Configure-only check: inspect which archive the Debug link
# line uses.
echo "== [Debug] Rust staticlib profile"
dbg="$BUILD/tree-debug"
uv run --script "$SRC/rust/tools/linux-validate/stale_build.py" "$dbg" "$rustc_version" "$SRC"
cmake -S "$SRC" -B "$dbg" -G Ninja -DCMAKE_BUILD_TYPE=Debug \
  -DENABLE_UNIT_TESTS=OFF \
  -DENABLE_FRONTEND=OFF -DENABLE_SCRIPTING=OFF -DENABLE_BROWSER=OFF \
  -DENABLE_WEBSOCKET=OFF -DENABLE_AJA=OFF -DENABLE_WEBRTC=OFF \
  -DENABLE_NVENC=OFF -DENABLE_QSV11=OFF -DENABLE_VST=OFF -DENABLE_WAYLAND=ON \
  ${OBS_VERSION_OVERRIDE:+"-DOBS_VERSION_OVERRIDE=$OBS_VERSION_OVERRIDE"} "${build_number[@]}" \
  >"$dbg.configure.log" 2>&1 || { tail -40 "$dbg.configure.log"; exit 1; }
rust_archives=$(grep -ohE '/cargo/build/[^ $]*/liblibobs_rust\.a' "$dbg/build.ninja" | sort -u)
echo "$rust_archives"
if [ -z "$rust_archives" ] || grep -qv '/release/liblibobs_rust\.a$' <<<"$rust_archives"; then
  echo "FAIL: Debug libobs-c-reference links a non-release (panic=unwind) Rust staticlib"
  exit 1
fi

if [ "$tier2_launcher" = zccache ]; then
  echo "== zccache"
  zccache status | grep -E "Compilations|Hit rate|Artifacts" || true
else
  echo "== zccache stats skipped (Tier 2 launcher: ${tier2_launcher:-none})"
fi
