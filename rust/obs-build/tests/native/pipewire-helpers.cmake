# OBS::pipewire-helpers (#7694) for the integration replays, which build no Rust
# staticlib: its C reference, as plugins/linux-pipewire/CMakeLists.txt has it for
# the C backend.
get_filename_component(_pipewire_helpers_root "${CMAKE_CURRENT_LIST_DIR}/../../../.." ABSOLUTE)
pkg_check_modules(_pipewire_helpers REQUIRED IMPORTED_TARGET libpipewire-0.3)
add_library(
  pipewire-helpers-c-reference
  STATIC
  "${_pipewire_helpers_root}/plugins/linux-pipewire/build/linux-pipewire.helpers-c-reference+.h.c"
)
target_include_directories(
  pipewire-helpers-c-reference
  PUBLIC "${_pipewire_helpers_root}"
  PRIVATE "${_pipewire_helpers_root}/libobs"
)
target_link_libraries(pipewire-helpers-c-reference PRIVATE PkgConfig::_pipewire_helpers)
add_library(OBS::pipewire-helpers ALIAS pipewire-helpers-c-reference)
