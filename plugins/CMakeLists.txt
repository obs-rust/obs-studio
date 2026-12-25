cmake_minimum_required(VERSION 3.28...3.30)

if(NOT TARGET libobs)
  message(FATAL_ERROR "OBS Core modules require 'libobs' target.")
endif()

option(ENABLE_CORE_MODULES "Enable building OBS Core Modules" ON)
set_property(GLOBAL PROPERTY ENABLE_PLUGINS ${ENABLE_CORE_MODULES})

if(NOT ENABLE_CORE_MODULES)
  set_property(GLOBAL APPEND PROPERTY OBS_FEATURES_DISABLED "Core Modules")
  # libobs-core-modules compiles the generated list even with no modules.
  set_obs_core_modules()
  return()
endif()

set_property(GLOBAL APPEND PROPERTY OBS_FEATURES_ENABLED "Core Modules")

macro(check_obs_browser)
  if((OS_WINDOWS AND CMAKE_VS_PLATFORM_NAME MATCHES "(ARM64|x64)") OR OS_MACOS OR OS_LINUX)
    if(NOT EXISTS "${CMAKE_CURRENT_SOURCE_DIR}/obs-browser/CMakeLists.txt")
      message(FATAL_ERROR "Required submodule 'obs-browser' not available.")
    else()
      add_core_module(obs-browser)
      # A package built against a system CEF gets a version CI never tests
      # (#3834): fail below the minimum, warn for anything but the pin. The
      # submodule's find_package(CEF) set CEF_INCLUDE_DIR in its own scope.
      if(ENABLE_BROWSER)
        include("${CMAKE_SOURCE_DIR}/cmake/cef-version.cmake")
        get_directory_property(obs_cef_include_dir DIRECTORY obs-browser DEFINITION CEF_INCLUDE_DIR)
        obs_cef_platform(obs_cef_platform)
        obs_check_cef_version("${obs_cef_include_dir}" "${CMAKE_SOURCE_DIR}/CMakePresets.json" ${obs_cef_platform})
      endif()
      # The submodule's C++ sources include libobs/graphics/vec{2,3,4}.h and
      # libobs/util/profiler.h, whose nameless unions C4201 flags; the target is
      # defined by the submodule's own CMakeLists, so the exemption is applied
      # here (#2626).
      obs_msvc_exempt_c4201(obs-browser)
      # obs-browser-page-main.cpp's dead static function, C4505 (#2626).
      obs_msvc_exempt_c4505(obs-browser-helper)
      obs_clang_cl_relax_submodule(obs-browser sign-compare switch)
      obs_clang_cl_relax_submodule(obs-browser-helper switch)
    endif()
  else()
    add_custom_target(obs-browser)
    target_disable(obs-browser)
  endif()
endmacro()

macro(check_obs_websocket)
  if(NOT EXISTS "${CMAKE_CURRENT_SOURCE_DIR}/obs-websocket/CMakeLists.txt")
    message(FATAL_ERROR "Required submodule 'obs-websocket' not available.")
  else()
    add_core_module(obs-websocket)
    # Same C4201 exemption as obs-browser: the target comes from the submodule
    # (#2626).
    obs_msvc_exempt_c4201(obs-websocket)
    obs_clang_cl_relax_submodule(obs-websocket double-promotion missing-prototypes shorten-64-to-32)
  endif()
endmacro()

# Add plugins in alphabetical order to retain order in IDE projects
add_core_module(
    aja
    PLATFORMS WINDOWS MACOS LINUX
    WITH_MESSAGE
)
add_core_module(aja-output-ui PLATFORMS WINDOWS MACOS LINUX WITH_MESSAGE)
if(ENABLE_FRONTEND)
  add_core_module(asio-output-ui PLATFORMS WINDOWS WITH_MESSAGE)
endif()
add_core_module(coreaudio-encoder PLATFORMS WINDOWS MACOS)
add_core_module(
    decklink
    PLATFORMS WINDOWS MACOS LINUX
    WITH_MESSAGE
)
add_core_module(
    decklink-captions
    PLATFORMS WINDOWS MACOS LINUX
    WITH_MESSAGE
)
add_core_module(
    decklink-output-ui
    PLATFORMS WINDOWS MACOS LINUX
    WITH_MESSAGE
)
add_core_module(
    frontend-tools
    PLATFORMS WINDOWS MACOS LINUX
    WITH_MESSAGE
)
add_core_module(image-source)
add_core_module(linux-alsa PLATFORMS LINUX FREEBSD OPENBSD)
add_core_module(linux-capture PLATFORMS LINUX FREEBSD OPENBSD)
add_core_module(linux-jack PLATFORMS LINUX FREEBSD OPENBSD)
add_core_module(linux-pipewire PLATFORMS LINUX FREEBSD OPENBSD)
add_core_module(linux-pulseaudio PLATFORMS LINUX FREEBSD OPENBSD)
add_core_module(linux-v4l2 PLATFORMS LINUX FREEBSD OPENBSD)
add_core_module(mac-avcapture PLATFORMS MACOS)
add_core_module(mac-capture PLATFORMS MACOS)
add_core_module(mac-syphon PLATFORMS MACOS)
add_core_module(mac-videotoolbox PLATFORMS MACOS)
add_core_module(mac-virtualcam PLATFORMS MACOS)
add_core_module(nv-filters PLATFORMS WINDOWS)

check_obs_browser()

add_core_module(obs-ffmpeg)
add_core_module(obs-filters)
add_core_module(obs-libfdk)
option(ENABLE_MCP "Build the built-in MCP server plugin and attach bridge" ON)
if(ENABLE_MCP AND ENABLE_FRONTEND AND OBS_LIBOBS_BACKEND STREQUAL HYBRID)
  add_core_module(obs-mcp PLATFORMS WINDOWS MACOS LINUX)
endif()
add_core_module(obs-nvenc PLATFORMS WINDOWS LINUX)
add_core_module(obs-outputs)
add_core_module(
    obs-qsv11
    PLATFORMS WINDOWS LINUX
    ARCHITECTURES x64 x86_64
)
add_core_module(obs-text PLATFORMS WINDOWS)
add_core_module(obs-transitions)
add_core_module(
    obs-vst
    PLATFORMS WINDOWS MACOS LINUX
    WITH_MESSAGE
)
option(ENABLE_VST3 "Build the VST3 audio filter and scanner" OFF)
if(ENABLE_VST3 AND ENABLE_FRONTEND)
  _obs_architecture_matches(x64 _vst3_x64)
  _obs_architecture_matches(x86_64 _vst3_x86_64)
  if(OS_MACOS OR _vst3_x64 OR _vst3_x86_64)
    if(OBS_LIBOBS_BACKEND STREQUAL HYBRID)
      add_core_module(obs-vst3 PLATFORMS WINDOWS MACOS LINUX)
    else()
      message(STATUS "VST3 requires the HYBRID libobs backend and is disabled")
    endif()
  endif()
endif()
add_core_module(obs-webrtc)

check_obs_websocket()

add_core_module(obs-x264)
add_core_module(oss-audio PLATFORMS FREEBSD OPENBSD)
add_core_module(rtmp-services)
add_core_module(sndio PLATFORMS LINUX FREEBSD OPENBSD)
add_core_module(text-freetype2)
add_core_module(vlc-video WITH_MESSAGE)
if(ENABLE_FRONTEND AND OBS_LIBOBS_BACKEND STREQUAL HYBRID)
  add_core_module(win-asio PLATFORMS WINDOWS)
endif()
add_core_module(win-capture PLATFORMS WINDOWS)
add_core_module(win-dshow PLATFORMS WINDOWS)
add_core_module(win-wasapi PLATFORMS WINDOWS)

set_obs_core_modules()
