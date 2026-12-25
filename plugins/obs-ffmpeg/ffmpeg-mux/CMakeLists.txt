cmake_minimum_required(VERSION 3.28...3.30)

option(ENABLE_FFMPEG_MUX_DEBUG "Enable FFmpeg-mux debugging" OFF)

find_package(FFmpeg 8.0 REQUIRED COMPONENTS avcodec avutil avformat)

# The pipe reads the Rust port owns (mux-protocol.h, #7693). The original C
# stays the explicit reference and the OBS_LIBOBS_BACKEND=C implementation; the
# hybrid backend links the Rust staticlib through the OBS::mux-protocol
# interface. The unchanged tests use the same interface, as
# plugins/obs-filters does.
add_library(obs-mux-protocol-c-reference STATIC)
add_library(OBS::mux-protocol-c-reference ALIAS obs-mux-protocol-c-reference)
target_sources(obs-mux-protocol-c-reference PRIVATE build/ffmpeg-mux.protocol-c-reference+.h.c PUBLIC mux-protocol.h)
target_include_directories(obs-mux-protocol-c-reference PUBLIC "${CMAKE_SOURCE_DIR}")
set_target_properties(obs-mux-protocol-c-reference PROPERTIES FOLDER plugins/obs-ffmpeg POSITION_INDEPENDENT_CODE TRUE)
target_compile_options(
  obs-mux-protocol-c-reference
  PRIVATE "$<$<COMPILE_LANG_AND_ID:C,GNU,Clang,AppleClang>:-Wconversion;-Wsign-conversion;-Wfloat-conversion>"
)

add_library(obs-mux-protocol INTERFACE)
add_library(OBS::mux-protocol ALIAS obs-mux-protocol)
target_include_directories(obs-mux-protocol INTERFACE "${CMAKE_SOURCE_DIR}")
if(OBS_LIBOBS_BACKEND STREQUAL HYBRID)
  corrosion_import_crate(
    MANIFEST_PATH "${CMAKE_SOURCE_DIR}/Cargo.toml"
    CRATES obs-mux-protocol-plugin
    CRATE_TYPES staticlib
    PROFILE release
  )
  obs_serialize_cargo_build(obs-mux-protocol-plugin)
  target_link_libraries(obs-mux-protocol INTERFACE obs_mux_protocol_plugin-static)
  if(OS_LINUX)
    target_link_options(obs-mux-protocol INTERFACE "LINKER:--exclude-libs,ALL")
  endif()
else()
  target_link_libraries(obs-mux-protocol INTERFACE obs-mux-protocol-c-reference)
endif()

# What the helper is built from, apart from its core: the original C or Rust.
function(_obs_ffmpeg_mux_executable target)
  target_sources(
    ${target}
    PRIVATE
      $<$<PLATFORM_ID:Windows>:build/ffmpeg-mux.windows+.h.c>
      $<$<NOT:$<PLATFORM_ID:Windows>>:build/ffmpeg-mux.posix+.h.c>
      ffmpeg-mux-host.h
  )
  target_link_libraries(${target} PRIVATE OBS::libobs FFmpeg::avcodec FFmpeg::avutil FFmpeg::avformat)
  target_compile_definitions(${target} PRIVATE $<$<BOOL:${ENABLE_FFMPEG_MUX_DEBUG}>:ENABLE_FFMPEG_MUX_DEBUG>)
  # #2625: this target's conversions are fixed at the call sites, so the pins that
  # hide them are not needed here. The global -Wno-conversion / -Wno-sign-conversion /
  # -Wno-float-conversion only leave the flag lists once every target is ratcheted.
  target_compile_options(
    ${target}
    PRIVATE
      "$<$<COMPILE_LANG_AND_ID:C,AppleClang,Clang,GNU>:-Wconversion;-Wsign-conversion;-Wfloat-conversion>"
      "$<$<COMPILE_LANG_AND_ID:CXX,AppleClang,Clang,GNU>:-Wconversion;-Wsign-conversion;-Wfloat-conversion>"
  )
endfunction()

function(_obs_ffmpeg_mux_c_core target)
  target_sources(${target} PRIVATE build/ffmpeg-mux.core+.h.c ffmpeg-mux.h mux-protocol.h)
  target_link_libraries(${target} PRIVATE OBS::mux-protocol-c-reference $<$<PLATFORM_ID:Windows>:OBS::w32-pthreads>)
endfunction()

set_property(SOURCE build/ffmpeg-mux.core+.h.c APPEND PROPERTY COMPILE_OPTIONS "$<$<C_COMPILER_ID:MSVC>:/wd4996>")

add_executable(obs-ffmpeg-mux)
add_executable(OBS::ffmpeg-mux ALIAS obs-ffmpeg-mux)
_obs_ffmpeg_mux_executable(obs-ffmpeg-mux)

if(OBS_LIBOBS_BACKEND STREQUAL HYBRID)
  # The Rust core (rust/obs-mux-helper, #7693). release-unwind: it completes
  # the recording after a panic.
  corrosion_import_crate(
    MANIFEST_PATH "${CMAKE_SOURCE_DIR}/Cargo.toml"
    CRATES obs-mux-helper-plugin
    CRATE_TYPES staticlib
    PROFILE release-unwind
  )
  obs_serialize_cargo_build(obs-mux-helper-plugin)
  if(OBS_RUST_TSAN)
    corrosion_set_features(obs_mux_helper_plugin FEATURES tsan)
  endif()
  target_sources(obs-ffmpeg-mux PRIVATE build/ffmpeg-mux.adapter+.h.c mux-ffmpeg.h)
  target_link_libraries(obs-ffmpeg-mux PRIVATE obs_mux_helper_plugin-static)
  if(OS_LINUX)
    target_link_options(obs-ffmpeg-mux PRIVATE "LINKER:--exclude-libs,ALL")
  endif()

  # The original helper, which obs-studio-rust/tests/cli/ffmpeg_mux_helper.rs
  # compares with the Rust one. Nothing installs it.
  add_executable(obs-ffmpeg-mux-c-reference EXCLUDE_FROM_ALL)
  _obs_ffmpeg_mux_executable(obs-ffmpeg-mux-c-reference)
  _obs_ffmpeg_mux_c_core(obs-ffmpeg-mux-c-reference)
  set_target_properties(obs-ffmpeg-mux-c-reference PROPERTIES FOLDER plugins/obs-ffmpeg)
else()
  _obs_ffmpeg_mux_c_core(obs-ffmpeg-mux)
endif()

if(OBS_FFMPEG_MUX_NAME)
  set_target_properties(obs-ffmpeg-mux PROPERTIES OUTPUT_NAME "${OBS_FFMPEG_MUX_NAME}")
endif()

set_target_properties_obs(obs-ffmpeg-mux PROPERTIES FOLDER plugins/obs-ffmpeg)
