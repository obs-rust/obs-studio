cmake_minimum_required(VERSION 3.28...3.30)

add_library(obs-filters MODULE)
add_library(OBS::filters ALIAS obs-filters)

target_sources(obs-filters PRIVATE build/obs-filters.core+.h.c cube-lut.h)

# The device-independent DSP the Rust port owns (filters-dsp.h, #7368). The
# original C stays the explicit reference and the OBS_LIBOBS_BACKEND=C
# implementation; the hybrid backend links the Rust staticlib through the
# OBS::filters-dsp interface. The unchanged tests use the same interface, so
# they exercise whichever backend is built, as shared/happy-eyeballs does.
add_library(obs-filters-dsp-c-reference STATIC)
add_library(OBS::filters-dsp-c-reference ALIAS obs-filters-dsp-c-reference)
target_sources(obs-filters-dsp-c-reference PRIVATE build/obs-filters.dsp-c-reference+.h.c PUBLIC filters-dsp.h)
target_include_directories(obs-filters-dsp-c-reference PUBLIC "${CMAKE_SOURCE_DIR}")
set_target_properties(obs-filters-dsp-c-reference PROPERTIES FOLDER plugins/obs-filters POSITION_INDEPENDENT_CODE TRUE)
target_compile_options(
  obs-filters-dsp-c-reference
  PRIVATE "$<$<COMPILE_LANG_AND_ID:C,GNU,Clang,AppleClang>:-Wconversion;-Wsign-conversion;-Wfloat-conversion>"
)

add_library(obs-filters-dsp INTERFACE)
add_library(OBS::filters-dsp ALIAS obs-filters-dsp)
target_include_directories(obs-filters-dsp INTERFACE "${CMAKE_SOURCE_DIR}")
if(OBS_LIBOBS_BACKEND STREQUAL HYBRID)
  corrosion_import_crate(
    MANIFEST_PATH "${CMAKE_SOURCE_DIR}/Cargo.toml"
    CRATES obs-filters-plugin
    CRATE_TYPES staticlib
    PROFILE "${OBS_RUST_PROFILE}"
  )
  obs_serialize_cargo_build(obs-filters-plugin)
  target_link_libraries(obs-filters-dsp INTERFACE obs_filters_plugin-static)
  if(OS_LINUX)
    target_link_options(obs-filters-dsp INTERFACE "LINKER:--exclude-libs,ALL")
  endif()
else()
  target_link_libraries(obs-filters-dsp INTERFACE obs-filters-dsp-c-reference)
endif()

target_link_libraries(obs-filters PRIVATE OBS::libobs OBS::filters-dsp $<$<PLATFORM_ID:Windows>:OBS::w32-pthreads>)

# #2625: this target's conversions are fixed at the call sites, so the pins that
# hide them are not needed here. The global -Wno-conversion / -Wno-sign-conversion /
# -Wno-float-conversion only leave the flag lists once every target is ratcheted.
target_compile_options(
  obs-filters
  PRIVATE "$<$<COMPILE_LANG_AND_ID:C,GNU,Clang,AppleClang>:-Wconversion;-Wsign-conversion;-Wfloat-conversion>"
)

include(cmake/speexdsp.cmake)
include(cmake/rnnoise.cmake)

if(OS_WINDOWS)
  configure_file(cmake/windows/obs-module.rc.in obs-filters.rc)
  target_sources(obs-filters PRIVATE obs-filters.rc)
endif()

set_target_properties_obs(obs-filters PROPERTIES FOLDER plugins PREFIX "")
