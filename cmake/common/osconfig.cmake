# OBS CMake operating system bootstrap module

include_guard(GLOBAL)

# A cross build names its target in CMAKE_SYSTEM_NAME (the macos-cross preset);
# otherwise the target is the host.
if(CMAKE_SYSTEM_NAME)
  set(_obs_target_system "${CMAKE_SYSTEM_NAME}")
else()
  set(_obs_target_system "${CMAKE_HOST_SYSTEM_NAME}")
endif()

if(_obs_target_system STREQUAL "Windows")
  set(CMAKE_C_EXTENSIONS FALSE)
  set(CMAKE_CXX_EXTENSIONS FALSE)
  list(APPEND CMAKE_MODULE_PATH "${CMAKE_CURRENT_SOURCE_DIR}/cmake/windows")
  set(OS_WINDOWS TRUE)
elseif(_obs_target_system STREQUAL "Darwin")
  set(CMAKE_C_EXTENSIONS FALSE)
  set(CMAKE_CXX_EXTENSIONS FALSE)
  list(APPEND CMAKE_MODULE_PATH "${CMAKE_CURRENT_SOURCE_DIR}/cmake/macos")
  set(OS_MACOS TRUE)
elseif(_obs_target_system MATCHES "Linux|FreeBSD|OpenBSD")
  set(CMAKE_CXX_EXTENSIONS FALSE)
  list(APPEND CMAKE_MODULE_PATH "${CMAKE_CURRENT_SOURCE_DIR}/cmake/linux")
  string(TOUPPER "${_obs_target_system}" _SYSTEM_NAME_U)
  set(OS_${_SYSTEM_NAME_U} TRUE)

  option(ENABLE_FLATPAK "Enable Flatpak-specific implementations." OFF)
  mark_as_advanced(ENABLE_FLATPAK)

  if(OS_LINUX AND ENABLE_FLATPAK)
    set(OS_FLATPAK TRUE)
  else()
    set(OS_FLATPAK FALSE)
  endif()
endif()
