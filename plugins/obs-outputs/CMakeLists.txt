cmake_minimum_required(VERSION 3.28...3.30)

find_package(MbedTLS 3...<4 REQUIRED)

# The packages OBS builds with its own Mbed TLS (Windows and macOS from
# obs-deps, the Flatpak from obs-deps-buildstream) need at least 3.6.7: older
# releases have public advisories on the RTMPS client's certificate checks
# (obs-rust/obs-studio#1121). The AppImage checks its Mbed TLS with
# probe-mbedtls in build-aux/appimage/test-appimage.sh. Distribution packages
# use the distribution's Mbed TLS and are not checked here.
set(_mbedtls_minimum 3.6.7)
if((OS_WINDOWS OR OS_MACOS OR OS_FLATPAK) AND MbedTLS_VERSION VERSION_LESS _mbedtls_minimum)
  message(
    FATAL_ERROR
    "Mbed TLS ${MbedTLS_VERSION} is too old: at least ${_mbedtls_minimum} is required (public advisories, see obs-rust/obs-studio#1121)."
  )
endif()
unset(_mbedtls_minimum)

find_package(ZLIB REQUIRED)
find_package(jansson REQUIRED)

if(NOT TARGET happy-eyeballs)
  add_subdirectory("${CMAKE_SOURCE_DIR}/shared/happy-eyeballs" "${CMAKE_BINARY_DIR}/shared/happy-eyeballs")
endif()

if(NOT TARGET OBS::opts-parser)
  add_subdirectory("${CMAKE_SOURCE_DIR}/shared/opts-parser" "${CMAKE_BINARY_DIR}/shared/opts-parser")
endif()

if(NOT TARGET OBS::bpm)
  add_subdirectory("${CMAKE_SOURCE_DIR}/shared/bpm" bpm)
endif()

# The packet writers the Rust port owns (outputs-mux.h, #7692). The original C
# stays the explicit reference and the OBS_LIBOBS_BACKEND=C implementation. Its
# FLV writer calls librtmp's AMF encoders, which its consumer compiles
# (librtmp/amf.c).
add_library(obs-outputs-mux-c-reference STATIC)
add_library(OBS::outputs-mux-c-reference ALIAS obs-outputs-mux-c-reference)
target_sources(
  obs-outputs-mux-c-reference
  PRIVATE
    build/obs-outputs.codec-c-reference+.h.c
    build/obs-outputs.mp4-c-reference+.h.c
    build/obs-outputs.mux-c-reference+.h.c
  PUBLIC outputs-mux.h
)
target_include_directories(obs-outputs-mux-c-reference PUBLIC "${CMAKE_SOURCE_DIR}")
# The HEVC half follows the build option here: the cross-built libobs of
# cmake/cross does not pass ENABLE_HEVC on, as the real one does.
target_compile_definitions(obs-outputs-mux-c-reference PRIVATE NO_CRYPTO $<$<BOOL:${ENABLE_HEVC}>:ENABLE_HEVC>)
target_link_libraries(obs-outputs-mux-c-reference PUBLIC OBS::libobs)
set_target_properties(obs-outputs-mux-c-reference PROPERTIES FOLDER plugins/obs-outputs POSITION_INDEPENDENT_CODE TRUE)
target_compile_options(
  obs-outputs-mux-c-reference
  PRIVATE "$<$<COMPILE_LANG_AND_ID:C,GNU,Clang,AppleClang>:-Wconversion;-Wsign-conversion;-Wfloat-conversion>"
)

# What obs-outputs and the tests that compile its sources link: the packet
# writers and happy-eyeballs, from the C references or from Rust. Two Rust
# staticlibs cannot share a link (each has its own copy of std, whose symbols
# clash), so the hybrid backend takes both from obs-outputs-plugin, and a
# target that links this must not link OBS::happy-eyeballs too.
add_library(obs-outputs-helpers INTERFACE)
add_library(OBS::outputs-helpers ALIAS obs-outputs-helpers)
if(OBS_LIBOBS_BACKEND STREQUAL HYBRID)
  corrosion_import_crate(
    MANIFEST_PATH "${CMAKE_SOURCE_DIR}/Cargo.toml"
    CRATES obs-outputs-plugin
    CRATE_TYPES staticlib
    PROFILE release
  )
  obs_serialize_cargo_build(obs-outputs-plugin)
  target_include_directories(
    obs-outputs-helpers
    INTERFACE
      "${CMAKE_SOURCE_DIR}"
      "${CMAKE_SOURCE_DIR}/shared/happy-eyeballs"
      "${CMAKE_SOURCE_DIR}/shared/happy-eyeballs/hosts/$<IF:$<PLATFORM_ID:Windows>,windows,posix>"
  )
  target_link_libraries(obs-outputs-helpers INTERFACE obs_outputs_plugin-static OBS::libobs)
  if(OS_WINDOWS)
    target_link_libraries(obs-outputs-helpers INTERFACE ws2_32)
  endif()
  if(OS_LINUX)
    target_link_options(obs-outputs-helpers INTERFACE "LINKER:--exclude-libs,ALL")
  endif()
else()
  target_link_libraries(obs-outputs-helpers INTERFACE obs-outputs-mux-c-reference OBS::happy-eyeballs-c-reference)
endif()

add_library(obs-outputs MODULE)
add_library(OBS::outputs ALIAS obs-outputs)

target_sources(
  obs-outputs
  PRIVATE
    $<$<BOOL:${ENABLE_HEVC}>:rtmp-hevc.h>
    build/obs-outputs.core+.h.c
    build/obs-outputs.av1+.h.c
    build/obs-outputs.mp4-mux+.h.c
    build/obs-outputs.rtmp+.h.c
    flv-mux.h
    librtmp/amf.c
    librtmp/amf.h
    librtmp/bytes.h
    librtmp/cencode.c
    librtmp/cencode.h
    librtmp/handshake.h
    librtmp/hashswf.c
    librtmp/http.h
    librtmp/log.c
    librtmp/log.h
    librtmp/md5.c
    librtmp/md5.h
    librtmp/parseurl.c
    librtmp/rtmp.c
    librtmp/rtmp.h
    librtmp/rtmp_sys.h
    mp4-mux-internal.h
    mp4-mux.h
    build/obs-outputs.net-if+.h.c
    $<$<PLATFORM_ID:Windows>:build/obs-outputs.net-if-host-windows+.h.c>
    $<$<NOT:$<PLATFORM_ID:Windows>>:build/obs-outputs.net-if-host-posix+.h.c>
    $<$<NOT:$<PLATFORM_ID:Windows>>:build/obs-outputs.rtmp-host-posix+.h.c>
    $<$<PLATFORM_ID:Windows>:build/obs-outputs.host-windows+.h.c>
    $<$<NOT:$<PLATFORM_ID:Windows>>:build/obs-outputs.host-posix+.h.c>
    obs-outputs-host.h
    rtmp-stream-host.h
    net-if-host.h
    net-if.h
    obs-output-ver.h
    outputs-mux.h
    rtmp-av1.h
    rtmp-helpers.h
    rtmp-stream.h
    utils.h
)

# Unity groups (BUILD.md) behind a condition, listed plainly: groups.cmake
# doesn't read sources behind generator expressions.
if(ENABLE_HEVC)
  target_sources(obs-outputs PRIVATE build/obs-outputs.hevc+.h.c)
endif()
if(OS_WINDOWS)
  target_sources(obs-outputs PRIVATE build/obs-outputs.windows+.h.c)
endif()

target_compile_definitions(obs-outputs PRIVATE USE_MBEDTLS CRYPTO)

# Each host's net-if-os.h, included by net-if.h (#851).
target_include_directories(
  obs-outputs
  PRIVATE "${CMAKE_CURRENT_SOURCE_DIR}/hosts/$<IF:$<PLATFORM_ID:Windows>,windows,posix>"
)

# Vendored librtmp (C89 code that casts away const throughout) is not ported
# or edited here; -Wcast-qual, -Wshadow and -Wpedantic (its __FUNCTION__ use;
# obs-rust/obs-studio#516, #2623) cover our own sources. The same exemption
# covers the MSVC /W4-only classes librtmp trips (#2626): C4244 the
# `MD5_u32plus` state shifted down into its `unsigned char` digest in md5.c,
# C4245 an int stored in SOCKET/uint8_t, C4456 its shadowed loop counter `i`,
# C4706 its `while ((s = ...))` assignment conditions, and C4702 the tail it
# leaves unreachable after its own error exits. These are per-source options: the
# Visual Studio generator does honour them, which the 2026-10-28 app-lane runs
# on this branch show (the C4245/C4456/C4706 findings stop being reported).
# #2625: the conversion classes are exempt here for the same reason — librtmp is
# vendored, not ported, and its 326 implicit conversions in 5 units are not ours
# to restate. Every other source in this target is clean with the groups on.
set_source_files_properties(
  librtmp/amf.c
  librtmp/cencode.c
  librtmp/hashswf.c
  librtmp/log.c
  librtmp/md5.c
  librtmp/parseurl.c
  librtmp/rtmp.c
  PROPERTIES
    COMPILE_OPTIONS
      "$<$<COMPILE_LANG_AND_ID:C,AppleClang,Clang,GNU>:-Wno-cast-qual;-Wno-shadow;-Wno-pedantic;-Wno-missing-prototypes;-Wno-strict-prototypes;-Wno-conversion;-Wno-sign-conversion>;$<$<COMPILE_LANG_AND_ID:C,Clang>:-Wno-parentheses;-Wno-sign-compare;-Wno-unused-function>;$<$<COMPILE_LANG_AND_ID:C,MSVC>:/wd4244;/wd4245;/wd4456;/wd4702;/wd4706>"
)

target_compile_options(
  obs-outputs
  PRIVATE
    $<$<COMPILE_LANG_AND_ID:C,AppleClang,Clang>:-Wno-comma>
    $<$<AND:$<PLATFORM_ID:Linux,FreeBSD,OpenBSD>,$<COMPILE_LANG_AND_ID:C,Clang>>:-Wno-error=unreachable-code>
    # #2625: the conversions in this target's own sources are fixed at the call
    # sites, so the pins that hide them are not needed here. The global
    # -Wno-conversion / -Wno-sign-conversion / -Wno-float-conversion only leave
    # the flag lists once every target is ratcheted.
    $<$<COMPILE_LANG_AND_ID:C,CXX,GNU,Clang,AppleClang>:-Wconversion;-Wsign-conversion;-Wfloat-conversion>
)

target_link_libraries(
  obs-outputs
  PRIVATE
    OBS::libobs
    OBS::outputs-helpers
    OBS::opts-parser
    OBS::bpm
    MbedTLS::mbedtls
    ZLIB::ZLIB
    jansson::jansson
    $<$<PLATFORM_ID:Windows>:OBS::w32-pthreads>
    $<$<PLATFORM_ID:Windows>:crypt32>
    $<$<PLATFORM_ID:Windows>:iphlpapi>
    $<$<PLATFORM_ID:Windows>:winmm>
    $<$<PLATFORM_ID:Windows>:ws2_32>
    "$<$<PLATFORM_ID:Darwin>:$<LINK_LIBRARY:FRAMEWORK,Foundation.framework>>"
    "$<$<PLATFORM_ID:Darwin>:$<LINK_LIBRARY:FRAMEWORK,Security.framework>>"
)

# Remove once jansson has been fixed on obs-deps
target_link_options(
  obs-outputs
  PRIVATE $<$<PLATFORM_ID:Windows>:/IGNORE:4098> $<$<AND:$<PLATFORM_ID:Windows>,$<CONFIG:DEBUG>>:/NODEFAULTLIB:MSVCRT>
)

if(OS_WINDOWS)
  configure_file(cmake/windows/obs-module.rc.in obs-outputs.rc)
  target_sources(obs-outputs PRIVATE obs-outputs.rc)
endif()

set_target_properties_obs(obs-outputs PROPERTIES FOLDER plugins/obs-outputs PREFIX "")
