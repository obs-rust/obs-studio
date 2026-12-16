cmake_minimum_required(VERSION 3.28...3.30)

add_executable(obs-studio-rust-cli build/obs-mcp-attach+.hpp.cpp)

corrosion_import_crate(
  MANIFEST_PATH "${CMAKE_SOURCE_DIR}/Cargo.toml"
  CRATES obs-studio-rust
  CRATE_TYPES staticlib
  PROFILE release
)
obs_serialize_cargo_build(obs-studio-rust)

target_link_libraries(
  obs-studio-rust-cli
  PRIVATE obs_studio_rust-static "$<$<PLATFORM_ID:Darwin>:$<LINK_LIBRARY:FRAMEWORK,CoreFoundation.framework>>"
)

if(OS_WINDOWS)
  obs_msvc_exempt_c4201(obs-studio-rust-cli)
endif()

set_target_properties_obs(obs-studio-rust-cli PROPERTIES FOLDER plugins/obs-mcp OUTPUT_NAME obs-studio-rust)
