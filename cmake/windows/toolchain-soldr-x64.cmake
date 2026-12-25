# Toolchain file for building the Windows x64 app on Linux with soldr's clang-cl,
# lld-link and Windows SDK (preset windows-cross-x64, #7840).
#
# The first read of a configure asks soldr for the tools, so a new soldr or SDK
# reaches an existing build tree. CMake's compiler checks run this file again in
# projects of their own and use the answer the main project got.

set(_obs_toolchain "${CMAKE_CURRENT_LIST_DIR}/../../.deps/windows-cross/toolchain-x64.cmake")
get_property(_obs_in_check GLOBAL PROPERTY IN_TRY_COMPILE)
get_property(_obs_toolchain_ready GLOBAL PROPERTY OBS_WINDOWS_CROSS_TOOLCHAIN_READY)
if(NOT _obs_in_check AND NOT _obs_toolchain_ready)
  include("${CMAKE_CURRENT_LIST_DIR}/../common/soldr.cmake")
  obs_soldr_cross_toolchain(win-x64 "${_obs_toolchain}" DRIVER_MODE cl)
  set_property(GLOBAL PROPERTY OBS_WINDOWS_CROSS_TOOLCHAIN_READY TRUE)
endif()
include("${_obs_toolchain}")
