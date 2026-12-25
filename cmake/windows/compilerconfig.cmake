# OBS CMake Windows compiler configuration module

include_guard(GLOBAL)

include(ccache)
if(CMAKE_CROSSCOMPILING)
  # soldr's cache (ENABLE_ZCCACHE), as on Linux and macOS.
  include(zccache)
endif()
include(compiler_common)

if(ENABLE_CCACHE AND CCACHE_PROGRAM)
  if(CMAKE_C_COMPILER_ID STREQUAL "MSVC")
    file(COPY_FILE ${CCACHE_PROGRAM} "${CMAKE_CURRENT_BINARY_DIR}/cl.exe")
    set(
      CMAKE_VS_GLOBALS
      "CLToolExe=cl.exe"
      "CLToolPath=${CMAKE_BINARY_DIR}"
      "TrackFileAccess=false"
      "UseMultiToolTask=true"
    )
    # Ccache does not support debug information stored in program database (PDB) files
    set(CMAKE_MSVC_DEBUG_INFORMATION_FORMAT Embedded)
  elseif(CMAKE_C_COMPILER_ID STREQUAL "Clang")
    file(COPY_FILE ${CCACHE_PROGRAM} "${CMAKE_CURRENT_BINARY_DIR}/clang-cl.exe")
    set(
      CMAKE_VS_GLOBALS
      "CLToolExe=clang-cl.exe"
      "CLToolPath=${CMAKE_BINARY_DIR}"
      "TrackFileAccess=false"
      "UseMultiToolTask=true"
    )
  endif()
endif()

# CMake 3.24 introduces a bug mistakenly interpreting MSVC as supporting the '-pthread' compiler flag
if(CMAKE_VERSION VERSION_EQUAL 3.24.0)
  set(THREADS_HAVE_PTHREAD_ARG FALSE)
endif()

# CMake 3.25 changed the way symbol generation is handled on Windows. Ccache cannot cache objects whose debug
# information goes to a shared program database (/Zi), so keep it embedded (/Z7) when ccache is in use.
if(CMAKE_VERSION VERSION_GREATER_EQUAL 3.25.0)
  if(CMAKE_C_COMPILER_ID STREQUAL "MSVC" AND NOT (ENABLE_CCACHE AND CCACHE_PROGRAM))
    set(CMAKE_MSVC_DEBUG_INFORMATION_FORMAT ProgramDatabase)
  else()
    set(CMAKE_MSVC_DEBUG_INFORMATION_FORMAT Embedded)
  endif()
endif()

message(DEBUG "Current Windows API version: ${CMAKE_VS_WINDOWS_TARGET_PLATFORM_VERSION}")
if(CMAKE_VS_WINDOWS_TARGET_PLATFORM_VERSION_MAXIMUM)
  message(DEBUG "Maximum Windows API version: ${CMAKE_VS_WINDOWS_TARGET_PLATFORM_VERSION_MAXIMUM}")
endif()

if(CMAKE_VS_WINDOWS_TARGET_PLATFORM_VERSION VERSION_LESS 10.0.20348)
  message(
    FATAL_ERROR
    "OBS requires Windows SDK version 10.0.20348.0 or more recent.\n"
    "Please download and install the most recent Windows SDK."
  )
endif()

set(_obs_msvc_c_options /MP /Zc:__cplusplus /Zc:preprocessor)
set(_obs_msvc_cpp_options /MP /Zc:__cplusplus /Zc:preprocessor)

if(CMAKE_CXX_STANDARD GREATER_EQUAL 20)
  list(APPEND _obs_msvc_cpp_options /Zc:char8_t-)
endif()

# cl.exe reports an unused static function (C4505, #7923), so clang-cl does too. Replaced, not appended: CMake drops
# a repeated option, which would lose the -Wno-unused-function of a target with generated code.
list(TRANSFORM _obs_clang_c_options REPLACE "^-Wno-unused-function$" "-Wunused-function")
list(TRANSFORM _obs_clang_cxx_options REPLACE "^-Wno-unused-function$" "-Wunused-function")

add_compile_options(
  /W4
  /utf-8
  /Brepro
  /permissive-
  "$<$<COMPILE_LANG_AND_ID:C,MSVC>:${_obs_msvc_c_options}>"
  "$<$<COMPILE_LANG_AND_ID:CXX,MSVC>:${_obs_msvc_cpp_options}>"
  "$<$<COMPILE_LANG_AND_ID:C,Clang>:${_obs_clang_c_options}>"
  "$<$<COMPILE_LANG_AND_ID:CXX,Clang>:${_obs_clang_cxx_options}>"
  # The only warnings switched off for our own code with clang-cl. Both report an
  # extension we use on purpose; ci/test_msvc_warning_level.py wants a reason
  # above each and rejects a third.
  # `, ##__VA_ARGS__` in the blog() wrappers, allowed on Linux as well (#3398):
  $<$<COMPILE_LANG_AND_ID:C,CXX,Clang>:-Wno-gnu-zero-variadic-macro-arguments>
  # __int32 in the public header libobs/util/threading-windows.h, and __try:
  $<$<COMPILE_LANG_AND_ID:C,CXX,Clang>:-Wno-language-extension-token>
  $<$<NOT:$<CONFIG:Debug>>:/Gy>
  $<$<NOT:$<CONFIG:Debug>>:/Oi>
)

add_compile_definitions(
  NOMINMAX
  UNICODE
  _UNICODE
  _CRT_SECURE_NO_WARNINGS
  _CRT_NONSTDC_NO_WARNINGS
  $<$<CONFIG:DEBUG>:DEBUG>
  $<$<CONFIG:DEBUG>:_DEBUG>
)

# Visual Studio sets "/LTCG:INCREMENTAL" when "Whole Program Optimization" is enabled for a x86 or x64 target. To
# ensure "proper" link-time optimization, the LTCG flag has to be explicitly added here. Shipped RelWithDebInfo builds
# opt in through OBS_RELWITHDEBINFO_IPO (#6575).
add_link_options(
  $<$<OR:$<CONFIG:Release>,$<CONFIG:MinSizeRel>>:/LTCG>
  $<$<AND:$<CONFIG:RelWithDebInfo>,$<BOOL:${OBS_RELWITHDEBINFO_IPO}>>:/LTCG>
  $<$<OR:$<CONFIG:Release>,$<CONFIG:MinSizeRel>>:/OPT:REF>
  $<$<AND:$<CONFIG:RelWithDebInfo>,$<BOOL:${OBS_RELWITHDEBINFO_IPO}>>:/OPT:REF>
  $<$<OR:$<CONFIG:Release>,$<CONFIG:MinSizeRel>>:/OPT:ICF>
  $<$<AND:$<CONFIG:RelWithDebInfo>,$<BOOL:${OBS_RELWITHDEBINFO_IPO}>>:/OPT:ICF>
  $<$<OR:$<CONFIG:Release>,$<CONFIG:MinSizeRel>>:/EMITTOOLVERSIONINFO:NO>
  /DEBUG
  /Brepro
)
