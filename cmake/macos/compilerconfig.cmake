# OBS CMake macOS compiler configuration module

include_guard(GLOBAL)

option(ENABLE_COMPILER_TRACE "Enable clang time-trace" OFF)
mark_as_advanced(ENABLE_COMPILER_TRACE)

if(NOT XCODE)
  # The Linux cross build (ci/macos_app_build.py, #7122): Ninja with soldr's Darwin toolchain file. Anything else
  # that is not Xcode is refused, as before.
  if(NOT CMAKE_CROSSCOMPILING)
    message(FATAL_ERROR "Building OBS Studio on macOS requires the Xcode generator, or the macos-cross preset.")
  endif()
  # Ninja needs distinct compiler rules so .m/.mm files never consume a C/C++ PCH.
  set(CMAKE_OBJC_COMPILER "${CMAKE_C_COMPILER}")
  set(CMAKE_OBJC_COMPILER_TARGET "${CMAKE_C_COMPILER_TARGET}")
  set(CMAKE_OBJCXX_COMPILER "${CMAKE_CXX_COMPILER}")
  set(CMAKE_OBJCXX_COMPILER_TARGET "${CMAKE_CXX_COMPILER_TARGET}")
  set(_previous_try_type "${CMAKE_TRY_COMPILE_TARGET_TYPE}")
  set(CMAKE_TRY_COMPILE_TARGET_TYPE STATIC_LIBRARY)
  enable_language(OBJC OBJCXX)
  set(CMAKE_TRY_COMPILE_TARGET_TYPE "${_previous_try_type}")
  add_link_options("$<$<LINK_LANGUAGE:OBJC,OBJCXX>:-fuse-ld=lld>")

  # FindCURL otherwise accepts the Linux host's pkg-config result.
  set(CURL_NO_CURL_CMAKE TRUE)
  set(ENV{PKG_CONFIG_LIBDIR} "${CMAKE_OSX_SYSROOT}/usr/lib/pkgconfig")
  set(ENV{PKG_CONFIG_PATH} "")
  set(CURL_INCLUDE_DIR "${CMAKE_OSX_SYSROOT}/usr/include")
  set(CURL_LIBRARY "${CMAKE_OSX_SYSROOT}/usr/lib/libcurl.tbd")
  set(CURL_LIBRARY_RELEASE "${CURL_LIBRARY}")

  set(obs_macos_minimum_sdk 26.5) # Keep in sync with check_sdk_requirements() below
  if(NOT EXISTS "${CMAKE_OSX_SYSROOT}/SDKSettings.json")
    message(FATAL_ERROR "The macOS SDK at CMAKE_OSX_SYSROOT='${CMAKE_OSX_SYSROOT}' has no SDKSettings.json.")
  endif()
  file(READ "${CMAKE_OSX_SYSROOT}/SDKSettings.json" obs_macos_sdk_settings)
  string(JSON obs_macos_current_sdk GET "${obs_macos_sdk_settings}" Version)
  if(obs_macos_current_sdk VERSION_LESS obs_macos_minimum_sdk)
    message(
      FATAL_ERROR
      "Your macOS SDK version (${obs_macos_current_sdk}) is too low. The macOS ${obs_macos_minimum_sdk} SDK is required to build OBS."
    )
  endif()
endif()

enable_language(Swift)

include(compiler_common)

add_compile_options("$<$<NOT:$<COMPILE_LANGUAGE:Swift>>:-fopenmp-simd>")

# Test builds compute floats strictly (#3422): clang contracts a multiply and an
# add into an FMA by default on arm64 and Rust never does, so exact C-vs-Rust
# and golden float comparisons would depend on the host. Linux does the same
# (cmake/linux/compilerconfig.cmake); app and release builds keep the default.
if(ENABLE_UNIT_TESTS)
  add_compile_options("$<$<COMPILE_LANGUAGE:C,CXX,OBJC,OBJCXX>:-ffp-contract=off>")
endif()

if(CMAKE_CXX_STANDARD GREATER_EQUAL 20)
  add_compile_options($<$<COMPILE_LANGUAGE:CXX>:-fno-char8_t>)
endif()

# Ensure recent enough Xcode and platform SDK
function(check_sdk_requirements)
  set(obs_macos_minimum_sdk 26.5) # Keep in sync with Xcode
  set(obs_macos_minimum_xcode 26.5) # Keep in sync with SDK
  execute_process(
    COMMAND xcrun --sdk macosx --show-sdk-platform-version
    OUTPUT_VARIABLE obs_macos_current_sdk
    RESULT_VARIABLE result
    OUTPUT_STRIP_TRAILING_WHITESPACE
  )
  if(NOT result EQUAL 0)
    message(
      FATAL_ERROR
      "Failed to fetch macOS SDK version. "
      "Ensure that the macOS SDK is installed and that xcode-select points at the Xcode developer directory."
    )
  endif()
  message(DEBUG "macOS SDK version: ${obs_macos_current_sdk}")
  if(obs_macos_current_sdk VERSION_LESS obs_macos_minimum_sdk)
    message(
      FATAL_ERROR
      "Your macOS SDK version (${obs_macos_current_sdk}) is too low. "
      "The macOS ${obs_macos_minimum_sdk} SDK (Xcode ${obs_macos_minimum_xcode}) is required to build OBS."
    )
  endif()
  execute_process(COMMAND xcrun --find xcodebuild OUTPUT_VARIABLE obs_macos_xcodebuild RESULT_VARIABLE result)
  if(NOT result EQUAL 0)
    message(
      FATAL_ERROR
      "Xcode was not found. "
      "Ensure you have installed Xcode and that xcode-select points at the Xcode developer directory."
    )
  endif()
  message(DEBUG "Path to xcodebuild binary: ${obs_macos_xcodebuild}")
  if(XCODE_VERSION VERSION_LESS obs_macos_minimum_xcode)
    message(
      FATAL_ERROR
      "Your Xcode version (${XCODE_VERSION}) is too low. Xcode ${obs_macos_minimum_xcode} is required to build OBS."
    )
  endif()
endfunction()

if(XCODE)
  check_sdk_requirements()
endif()

# Enable dSYM generator for release builds
string(APPEND CMAKE_C_FLAGS_RELEASE " -g")
string(APPEND CMAKE_CXX_FLAGS_RELEASE " -g")
string(APPEND CMAKE_OBJC_FLAGS_RELEASE " -g")
string(APPEND CMAKE_OBJCXX_FLAGS_RELEASE " -g")

# Default ObjC compiler options used by Xcode:
#
# * -Wno-implicit-atomic-properties
# * -Wno-objc-interface-ivars
# * -Warc-repeated-use-of-weak
# * -Wno-arc-maybe-repeated-use-of-weak
# * -Wimplicit-retain-self
# * -Wduplicate-method-match
# * -Wshadow
# * -Wfloat-conversion
# * -Wobjc-literal-conversion
# * -Wno-selector
# * -Wno-strict-selector-match
# * -Wundeclared-selector
# * -Wdeprecated-implementations
# * -Wprotocol
# * -Werror=block-capture-autoreleasing
# * -Wrange-loop-analysis

# Default ObjC++ compiler options used by Xcode:
#
# * -Wno-non-virtual-dtor

add_compile_definitions(
  $<$<CONFIG:DEBUG>:DEBUG>
  $<$<NOT:$<COMPILE_LANGUAGE:Swift>>:$<$<CONFIG:DEBUG>:_DEBUG>>
  $<$<NOT:$<COMPILE_LANGUAGE:Swift>>:SIMDE_ENABLE_OPENMP>
)

if(ENABLE_COMPILER_TRACE)
  add_compile_options(
    $<$<NOT:$<COMPILE_LANGUAGE:Swift>>:-ftime-trace>
    "$<$<COMPILE_LANGUAGE:Swift>:SHELL:-Xfrontend -debug-time-expression-type-checking>"
    "$<$<COMPILE_LANGUAGE:Swift>:SHELL:-Xfrontend -debug-time-function-bodies>"
  )
  add_link_options(LINKER:-print_statistics)
endif()
