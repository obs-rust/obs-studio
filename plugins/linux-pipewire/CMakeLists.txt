cmake_minimum_required(VERSION 3.28...3.30)

option(ENABLE_PIPEWIRE "Enable PipeWire support" ON)
if(NOT ENABLE_PIPEWIRE)
  return()
endif()

find_package(PipeWire 0.3.33 REQUIRED)
find_package(Gio 2.76 REQUIRED)
find_package(Libdrm REQUIRED)
get_target_property(libdrm_include_directories Libdrm::Libdrm INTERFACE_INCLUDE_DIRECTORIES)

# The pure part the Rust port owns (pipewire-helpers.h, #7694). The original C
# stays the explicit reference and the OBS_LIBOBS_BACKEND=C implementation.
add_library(linux-pipewire-helpers-c-reference STATIC)
add_library(OBS::pipewire-helpers-c-reference ALIAS linux-pipewire-helpers-c-reference)
target_sources(
  linux-pipewire-helpers-c-reference
  PRIVATE build/linux-pipewire.helpers-c-reference+.h.c
  PUBLIC pipewire-helpers.h
)
target_include_directories(linux-pipewire-helpers-c-reference PUBLIC "${CMAKE_SOURCE_DIR}")
target_link_libraries(linux-pipewire-helpers-c-reference PRIVATE OBS::libobs PipeWire::PipeWire)
set_target_properties(
  linux-pipewire-helpers-c-reference
  PROPERTIES FOLDER plugins/linux-pipewire POSITION_INDEPENDENT_CODE TRUE
)
target_compile_options(
  linux-pipewire-helpers-c-reference
  PRIVATE "$<$<COMPILE_LANG_AND_ID:C,GNU,Clang,AppleClang>:-Wconversion;-Wsign-conversion;-Wfloat-conversion>"
)

# What linux-pipewire and the tests that compile its sources link.
add_library(linux-pipewire-helpers INTERFACE)
add_library(OBS::pipewire-helpers ALIAS linux-pipewire-helpers)
if(OBS_LIBOBS_BACKEND STREQUAL HYBRID)
  corrosion_import_crate(
    MANIFEST_PATH "${CMAKE_SOURCE_DIR}/Cargo.toml"
    CRATES obs-linux-pipewire-plugin
    CRATE_TYPES staticlib
    PROFILE "${OBS_RUST_PROFILE}"
  )
  obs_serialize_cargo_build(obs-linux-pipewire-plugin)
  target_include_directories(linux-pipewire-helpers INTERFACE "${CMAKE_SOURCE_DIR}")
  target_link_libraries(linux-pipewire-helpers INTERFACE obs_linux_pipewire_plugin-static)
  if(OS_LINUX)
    target_link_options(linux-pipewire-helpers INTERFACE "LINKER:--exclude-libs,ALL")
  endif()
else()
  target_link_libraries(linux-pipewire-helpers INTERFACE linux-pipewire-helpers-c-reference)
endif()

add_library(linux-pipewire MODULE)
add_library(OBS::pipewire ALIAS linux-pipewire)

if(PipeWire_VERSION VERSION_GREATER_EQUAL 0.3.60)
  target_enable_feature(linux-pipewire "PipeWire 0.3.60+ camera support")
  set(_HAS_PIPEWIRE_CAMERA TRUE)
else()
  set(_HAS_PIPEWIRE_CAMERA FALSE)
endif()

target_sources(
  linux-pipewire
  PRIVATE
    $<$<BOOL:${_HAS_PIPEWIRE_CAMERA}>:camera-portal.h>
    build/linux-pipewire.nix+.h.c
    formats.h
    frame-layout.h
    frame-pacing.h
    pipewire-audio.h
    pipewire-helpers.h
    pipewire.h
    portal.h
    reconnect-policy.h
    screencast-portal.h
)
# The camera portal's unity group (BUILD.md), listed plainly: groups.cmake
# doesn't read sources behind generator expressions.
if(_HAS_PIPEWIRE_CAMERA)
  target_sources(linux-pipewire PRIVATE build/linux-pipewire.nix-camera+.h.c)
endif()

target_include_directories(linux-pipewire PRIVATE ${libdrm_include_directories})

# #2625: this target's conversions are fixed at the call sites, so the pins that
# hide them are not needed here. The global -Wno-conversion / -Wno-sign-conversion /
# -Wno-float-conversion only leave the flag lists once every target is ratcheted.
target_compile_options(
  linux-pipewire
  PRIVATE "$<$<COMPILE_LANG_AND_ID:C,GNU,Clang,AppleClang>:-Wconversion;-Wsign-conversion;-Wfloat-conversion>"
)

target_link_libraries(
  linux-pipewire
  PRIVATE OBS::libobs OBS::glad OBS::pipewire-helpers PipeWire::PipeWire gio::gio
)

set_target_properties_obs(linux-pipewire PROPERTIES FOLDER plugins PREFIX "")
