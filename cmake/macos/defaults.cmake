# OBS CMake macOS defaults module

include_guard(GLOBAL)

# Set empty codesigning team if not specified as cache variable
if(NOT OBS_CODESIGN_TEAM)
  set(OBS_CODESIGN_TEAM "" CACHE STRING "OBS code signing team for macOS" FORCE)

  # Set ad-hoc codesigning identity if not specified as cache variable
  if(NOT OBS_CODESIGN_IDENTITY)
    set(OBS_CODESIGN_IDENTITY "-" CACHE STRING "OBS code signing identity for macOS" FORCE)
  endif()
endif()

if(XCODE)
  include(xcode)
else()
  # Ninja cross build (#7122): bundle.cmake emulates what the Xcode attributes do.
  include(bundle)
endif()

include(buildspec)

# The finders read install names with ${CMAKE_OTOOL}; a Linux cross build passes LLVM's llvm-otool
# (ci/macos_app_build.py, #7181), a Mac uses its own otool.
if(NOT CMAKE_OTOOL)
  set(CMAKE_OTOOL otool)
endif()

# A Linux cross build runs moc, uic and rcc from the pinned Linux host Qt (QT_HOST_PATH), not the Darwin prebuilt's
# Mach-O tools; Qt's imported targets are global (CMAKE_FIND_PACKAGE_TARGETS_GLOBAL below), so one deferred call at the
# top level rebinds them for every directory (#7181).
if(CMAKE_CROSSCOMPILING AND QT_HOST_PATH)
  include("${CMAKE_SOURCE_DIR}/cmake/cross/tier2-host-qt.cmake")
  set(OBS_SOURCE_ROOT "${CMAKE_SOURCE_DIR}")
  include("${OBS_SOURCE_ROOT}/cmake/cross/host-qt.cmake")
  if(QT_HOST_PATH STREQUAL "${OBS_SOURCE_ROOT}/.deps/host-${OBS_CROSS_HOST_QT_TAG}")
    _obs_cross_uic(_host_uic)
  endif()
  cmake_language(DEFER DIRECTORY "${CMAKE_SOURCE_DIR}" CALL obs_tier2_bind_host_qt "${QT_HOST_PATH}")
endif()

# SWIG hard codes the directory to its library directory at compile time. As obs-deps need to be relocatable, we need to
# force SWIG to look for its files in a directory relative to the PREFIX_PATH. The best way to ensure this is to set the
# SWIG_LIB environment variable.
foreach(path IN LISTS CMAKE_PREFIX_PATH)
  if(NOT DEFINED ENV{SWIG_LIB} AND EXISTS "${path}/bin/swig")
    set(ENV{SWIG_LIB} "${path}/share/swig/CURRENT")
    break()
  endif()
endforeach()

# Enable find_package targets to become globally available targets
set(CMAKE_FIND_PACKAGE_TARGETS_GLOBAL TRUE)
# Enable RPATH support for generated binaries
set(CMAKE_MACOSX_RPATH TRUE)
# Use RPATHs from build tree _in_ the build tree
set(CMAKE_BUILD_WITH_INSTALL_RPATH FALSE)
# Do not add default linker search paths to RPATH
set(CMAKE_INSTALL_RPATH_USE_LINK_PATH FALSE)
# Use common bundle-relative RPATH for installed targets
set(CMAKE_INSTALL_RPATH "@executable_path/../Frameworks")
# Ignore any dependent packages installed via Homebrew
list(APPEND CMAKE_IGNORE_PREFIX_PATH "/opt/homebrew" "/usr/local")

# Used for library exports only (obs-frontend-api)
set(OBS_LIBRARY_DESTINATION "lib")
set(OBS_INCLUDE_DESTINATION "include/obs")
set(OBS_CMAKE_DESTINATION "lib/cmake")

configure_file(
  "${CMAKE_CURRENT_SOURCE_DIR}/cmake/macos/resources/package.applescript"
  "${CMAKE_CURRENT_BINARY_DIR}/package.applescript"
  @ONLY
)
