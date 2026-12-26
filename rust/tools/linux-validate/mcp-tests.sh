#!/bin/bash
# Linux Tier 2: the in-process MCP server over the native libobs (#3319, epic
# #3283). obs-tests-app's mcp_stdio, mcp_libobs_backend and mcp_libobs_video
# cases exist only under the bundled-native feature, which needs the release
# libobs-rust staticlib (OBS_BUILD_RUST_ARCHIVE) and, for the screenshot and
# record cases, a graphics module, an X display and the plugins that provide
# color_source_v3, ffmpeg_muxer, obs_x264 and ffmpeg_aac. No other lane builds
# them, so this step runs them after validate.sh's native build, with
# OBS_MCP_REQUIRE_VIDEO=1 so a missing piece fails instead of skipping.
#
# usage: mcp-tests.sh <cmake build tree> <source tree>
set -euo pipefail

build=$(realpath "$1")
src=$(realpath "$2")

echo "== MCP: build the graphics module and plugins the video cases load"
cmake --build "$build" --target libobs-opengl image-source obs-ffmpeg obs-x264 obs-ffmpeg-mux obs-ffmpeg-mux-c-reference

# Everything below is located in the tree rather than assumed, so a CMake
# layout change fails here by name.
find_one() {
  local found
  found=$(find "$build" \( -type f -o -type l \) -name "$1" -not -path '*/CMakeFiles/*' | head -1)
  [ -n "$found" ] || { echo "FAIL: $1 was not built under $build" >&2; exit 1; }
  realpath "$found"
}
# Cargo's own staticlib (its .d depfile beside it), never Corrosion's copy in
# $build/libobs: CI's build directory is itself named tier2 (/__w/_temp/tier2).
archive=$(find "$build" -type f -name liblibobs_rust.a \( -path '*/cargo/build/*/tier2/liblibobs_rust.a' -o -path '*/cargo/build/*/release/liblibobs_rust.a' \) | head -1)
[ -n "$archive" ] || { echo "FAIL: no tier2 or release liblibobs_rust.a under $build" >&2; exit 1; }
archive=$(realpath "$archive")
opengl=$(find_one libobs-opengl.so)

# One flat plugin directory: obs_add_module_path loads every module in it.
modules="$build.mcp-modules"
rm -rf "$modules"
mkdir -p "$modules"
for plugin in image-source obs-ffmpeg obs-x264; do
  ln -s "$(find_one "$plugin.so")" "$modules/$plugin.so"
done
echo "== MCP: build obs-tests-app test binary"
# validate.sh exports ZCCACHE_DISABLE=1 when its standalone C/C++ zccache
# daemon could not be recovered; the plugin builds above keep that bypass.
# soldr's rustc wrapper runs its own daemon and store, and Forge requires it,
# so the cargo commands drop the bypass (#7241, forge-ci/setup-soldr#795).
OBS_BUILD_RUST_ARCHIVE="$archive" \
  env -u ZCCACHE_DISABLE soldr cargo test --no-run -p obs-studio-rust --features bundled-native \
    --target-dir "$build.mcp-tests" --test obs-tests-app

# ffmpeg_muxer starts the obs-ffmpeg-mux helper from the executable's own
# directory. Cargo 1.100+ (build-dir layout) places test binaries under
# `debug/build/<crate>/<hash>/out/` rather than `debug/deps/`, so copy the
# helper next to every built `obs_tests_app*` test executable.
mux=$(find_one '*ffmpeg-mux')
mux_name=$(basename "$mux")
mkdir -p "$build.mcp-tests/debug/deps"
cp "$mux" "$build.mcp-tests/debug/deps/$mux_name"
while IFS= read -r test_bin; do
  cp "$mux" "$(dirname "$test_bin")/$mux_name"
done < <(find "$build.mcp-tests/debug" -maxdepth 5 -type f -executable -name 'obs_tests_app*' ! -name '*.d')

echo "== MCP: archive=$archive graphics=$opengl modules=$(ls "$modules" | tr '\n' ' ')"

echo "== MCP: obs-tests-app mcp cases under xvfb-run"
OBS_BUILD_RUST_ARCHIVE="$archive" \
  OBS_MCP_REQUIRE_VIDEO=1 \
  OBS_MCP_GRAPHICS_MODULE="$opengl" \
  OBS_MCP_MODULE_BIN="$modules" \
  OBS_MCP_MODULE_DATA="$src/plugins/%module%/data" \
  OBS_MCP_DATA_PATH="$src/libobs/data" \
  LD_LIBRARY_PATH="$build/libobs${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}" \
  LP_NUM_THREADS=1 \
  xvfb-run -a '--server-args=-screen 0 1280x1024x24 -noreset' \
  env -u ZCCACHE_DISABLE soldr cargo test -p obs-studio-rust --features bundled-native \
    --target-dir "$build.mcp-tests" --test obs-tests-app -- mcp

# The obs-ffmpeg-mux process against the original C one (#7693).
echo "== obs-ffmpeg-mux: obs-tests-app helper cases"
OBS_BUILD_RUST_ARCHIVE="$archive" \
  OBS_FFMPEG_MUX_REQUIRE_HELPER=1 \
  OBS_FFMPEG_MUX_HELPER="$mux" \
  OBS_FFMPEG_MUX_HELPER_C="$(find_one obs-ffmpeg-mux-c-reference)" \
  LD_LIBRARY_PATH="$build/libobs${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}" \
  env -u ZCCACHE_DISABLE soldr cargo test -p obs-studio-rust --features bundled-native \
    --target-dir "$build.mcp-tests" --test obs-tests-app -- ffmpeg_mux_helper
