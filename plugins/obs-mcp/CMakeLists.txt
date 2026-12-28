cmake_minimum_required(VERSION 3.28...3.30)

if(NOT ENABLE_MCP)
  return()
endif()

if(NOT ENABLE_FRONTEND)
  return()
endif()

if(NOT OBS_LIBOBS_BACKEND STREQUAL HYBRID)
  return()
endif()

find_package(Qt6 REQUIRED Widgets)

add_subdirectory(attach)

add_library(obs-mcp MODULE)
add_library(OBS::mcp ALIAS obs-mcp)
add_dependencies(obs-mcp obs-studio-rust-cli)

target_sources(
  obs-mcp
  PRIVATE build/obs-mcp.plugin+.hpp.cpp build/obs-mcp.settings+.hpp.cpp obs-mcp-ffi.h obs-mcp-settings.hpp
)

target_compile_options(
  obs-mcp
  PRIVATE "$<$<COMPILE_LANG_AND_ID:CXX,AppleClang,Clang,GNU>:-Wconversion;-Wsign-conversion;-Wfloat-conversion>"
)

corrosion_import_crate(
  MANIFEST_PATH "${CMAKE_SOURCE_DIR}/Cargo.toml"
  CRATES obs-mcp-module
  CRATE_TYPES staticlib
  FEATURES embedded-host
  PROFILE "${OBS_RUST_PROFILE}"
)
obs_serialize_cargo_build(obs-mcp-module)

target_link_libraries(
  obs-mcp
  PRIVATE
    OBS::frontend-api
    OBS::libobs
    Qt::Widgets
    obs_mcp_module-static
    "$<$<PLATFORM_ID:Darwin>:$<LINK_LIBRARY:FRAMEWORK,CoreFoundation.framework>>"
)

if(OS_LINUX)
  target_link_options(obs-mcp PRIVATE "LINKER:--exclude-libs,ALL")
endif()

if(OS_WINDOWS)
  configure_file(cmake/windows/obs-module.rc.in obs-mcp.rc)
  target_sources(obs-mcp PRIVATE "${CMAKE_CURRENT_BINARY_DIR}/obs-mcp.rc")
  obs_msvc_exempt_c4201(obs-mcp)
endif()

set_target_properties_obs(obs-mcp PROPERTIES FOLDER plugins/obs-mcp PREFIX "" AUTOMOC ON)
