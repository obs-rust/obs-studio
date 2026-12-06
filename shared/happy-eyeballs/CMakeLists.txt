cmake_minimum_required(VERSION 3.28...3.30)

# The original C object library stays the explicit reference and the temporary
# OBS_LIBOBS_BACKEND=C implementation. The hybrid backend links the Rust
# staticlib through the OBS::happy-eyeballs interface below; the unchanged
# tests use the same interface, so they exercise whichever backend is built.
add_library(happy-eyeballs-c-reference OBJECT)
add_library(OBS::happy-eyeballs-c-reference ALIAS happy-eyeballs-c-reference)

target_sources(
  happy-eyeballs-c-reference
  PRIVATE
    build/happy-eyeballs.core+.h.c
    $<$<PLATFORM_ID:Windows>:${CMAKE_CURRENT_SOURCE_DIR}/hosts/windows/happy-eyeballs-platform.h>
    $<$<NOT:$<PLATFORM_ID:Windows>>:${CMAKE_CURRENT_SOURCE_DIR}/hosts/posix/happy-eyeballs-platform.h>
  PUBLIC
    happy-eyeballs.h
    $<$<PLATFORM_ID:Windows>:${CMAKE_CURRENT_SOURCE_DIR}/hosts/windows/happy-eyeballs-socket.h>
    $<$<NOT:$<PLATFORM_ID:Windows>>:${CMAKE_CURRENT_SOURCE_DIR}/hosts/posix/happy-eyeballs-socket.h>
)

# The platform layer (Winsock or BSD sockets) lives in hosts/<os>/ so the
# shared files have no platform conditionals (#847).
target_include_directories(
  happy-eyeballs-c-reference
  PUBLIC "${CMAKE_CURRENT_SOURCE_DIR}" "${CMAKE_CURRENT_SOURCE_DIR}/hosts/$<IF:$<PLATFORM_ID:Windows>,windows,posix>"
)

target_link_libraries(happy-eyeballs-c-reference PUBLIC OBS::libobs)

set_target_properties(happy-eyeballs-c-reference PROPERTIES FOLDER deps POSITION_INDEPENDENT_CODE TRUE)

# #2625: this target's conversions are fixed at the call sites, so the pins that
# hide them are not needed here. The global -Wno-conversion / -Wno-sign-conversion /
# -Wno-float-conversion only leave the flag lists once every target is ratcheted.
target_compile_options(
  happy-eyeballs-c-reference
  PRIVATE "$<$<COMPILE_LANG_AND_ID:C,AppleClang,Clang,GNU>:-Wconversion;-Wsign-conversion;-Wfloat-conversion>"
)

add_library(happy-eyeballs INTERFACE)
add_library(OBS::happy-eyeballs ALIAS happy-eyeballs)
target_include_directories(
  happy-eyeballs
  INTERFACE "${CMAKE_CURRENT_SOURCE_DIR}" "${CMAKE_CURRENT_SOURCE_DIR}/hosts/$<IF:$<PLATFORM_ID:Windows>,windows,posix>"
)
target_link_libraries(happy-eyeballs INTERFACE OBS::libobs)

if(OBS_LIBOBS_BACKEND STREQUAL HYBRID)
  corrosion_import_crate(
    MANIFEST_PATH "${CMAKE_SOURCE_DIR}/Cargo.toml"
    CRATES obs-happy-eyeballs-plugin
    CRATE_TYPES staticlib
    PROFILE release
  )
  obs_serialize_cargo_build(obs-happy-eyeballs-plugin)
  target_link_libraries(happy-eyeballs INTERFACE obs_happy_eyeballs_plugin-static)
  if(OS_WINDOWS)
    target_link_libraries(happy-eyeballs INTERFACE ws2_32)
  endif()
  if(OS_LINUX)
    target_link_options(happy-eyeballs INTERFACE "LINKER:--exclude-libs,ALL")
  endif()
else()
  # An OBJECT library's objects do not propagate through an INTERFACE link:
  # CMake only forwards `$<TARGET_OBJECTS:>` (a consumer of this interface
  # linked with "undefined reference" to every happy_eyeballs_*). Name the
  # objects explicitly; the interface above already carries the include
  # directories and `OBS::libobs` the consumers need.
  target_link_libraries(happy-eyeballs INTERFACE $<TARGET_OBJECTS:happy-eyeballs-c-reference>)
endif()
