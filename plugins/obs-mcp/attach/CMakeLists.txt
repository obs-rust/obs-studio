cmake_minimum_required(VERSION 3.28...3.30)

add_executable(obs-studio-rust-cli build/obs-mcp-attach+.hpp.cpp)

corrosion_import_crate(
  MANIFEST_PATH "${CMAKE_SOURCE_DIR}/Cargo.toml"
  CRATES obs-studio-rust
  CRATE_TYPES staticlib
  PROFILE "${OBS_RUST_PROFILE}"
)
obs_serialize_cargo_build(obs-studio-rust)

target_link_libraries(
  obs-studio-rust-cli
  PRIVATE obs_studio_rust-static "$<$<PLATFORM_ID:Darwin>:$<LINK_LIBRARY:FRAMEWORK,CoreFoundation.framework>>"
)

if(OS_WINDOWS)
  obs_msvc_exempt_c4201(obs-studio-rust-cli)
endif()

if(OS_MACOS)
  # macOS APFS is case-insensitive by default, so `obs-studio-rust` inside
  # Contents/MacOS/ would collide with the main GUI binary `OBS-Studio-Rust`.
  set(_obs_mcp_cli_output_name obs-studio-rust-cli)
else()
  set(_obs_mcp_cli_output_name obs-studio-rust)
endif()

set_target_properties_obs(
  obs-studio-rust-cli
  PROPERTIES FOLDER plugins/obs-mcp OUTPUT_NAME "${_obs_mcp_cli_output_name}"
)
