# soldr: finds soldr (or downloads the version CI pins), and locates the
# cross-compile toolchain it provisions for another OS.
#
# obs_soldr_find(<out-var>): path to a soldr executable. Uses OBS_SOLDR_EXECUTABLE
#   or soldr on PATH; otherwise downloads release v${OBS_SOLDR_VERSION} for this
#   host from github.com/zackees/soldr, checks its SHA256, and unpacks it under
#   OBS_SOLDR_DOWNLOAD_DIR (default: <build>/_deps/soldr-<version>).
#
# obs_soldr_cross_toolchain(<alias> <toolchain-file>): writes a CMake toolchain
#   file for <alias> (win-x64, mac-arm64, mac-x64) that compiles with
#   soldr's LLVM against soldr's SDK for that OS (Apple SDK, or the xwin MSVC
#   CRT + Windows SDK). The compiler, linker, archiver, resource compiler and
#   sysroot come from `soldr cc --target <triple> --print-*` (soldr#2335);
#   soldr's install layout is not an interface and is never parsed here.
#   With DRIVER_MODE cl (win-x64) the file is for building the app rather than for
#   compile checks: clang-cl, lld-link and llvm-lib, and CMake's own checks link.

include_guard(GLOBAL)

# Shared bootstrap record: ci/soldr-bootstrap.json is the single source of truth
# for the soldr version, repository, release tag and per-target SHA-256 +
# archive name (#8148). CMake and Docker (ci/docker_task.py) read this record so
# they select identical verified bytes, and bootstrap without soldr installed
# first. The digests mirror the release's SHA256SUMS (the verified installer
# metadata setup-soldr reuses). Keep in step with `version:` of
# zackees/setup-soldr in .github/workflows/ (ci/test_soldr_pin.py checks it).
set(_obs_soldr_bootstrap "${CMAKE_CURRENT_LIST_DIR}/../../ci/soldr-bootstrap.json")
if(NOT EXISTS "${_obs_soldr_bootstrap}")
  message(FATAL_ERROR "soldr: bootstrap record ${_obs_soldr_bootstrap} not found")
endif()
file(READ "${_obs_soldr_bootstrap}" _obs_soldr_record)
string(JSON OBS_SOLDR_VERSION GET "${_obs_soldr_record}" version)
string(JSON _obs_soldr_repo GET "${_obs_soldr_record}" repo)
string(JSON _obs_soldr_tag GET "${_obs_soldr_record}" release_tag)
string(REPLACE "+" "%2B" _obs_soldr_tag "${_obs_soldr_tag}")
foreach(
  _obs_triple
  x86_64-unknown-linux-gnu
  aarch64-unknown-linux-gnu
  x86_64-apple-darwin
  aarch64-apple-darwin
  x86_64-pc-windows-msvc
  aarch64-pc-windows-msvc
)
  string(JSON _obs_sha GET "${_obs_soldr_record}" targets ${_obs_triple} sha256)
  string(JSON _obs_archive GET "${_obs_soldr_record}" targets ${_obs_triple} archive)
  set(_obs_soldr_sha256_${_obs_triple} "${_obs_sha}")
  set(_obs_soldr_archive_${_obs_triple} "${_obs_archive}")
endforeach()

# Cross aliases: Rust/LLVM triple, CMake system name and processor.
set(_obs_cross_win-x64 x86_64-pc-windows-msvc Windows AMD64)
set(_obs_cross_mac-arm64 aarch64-apple-darwin Darwin arm64)
set(_obs_cross_mac-x64 x86_64-apple-darwin Darwin x86_64)
# No win-arm64: util/threading-windows.h (a public header) uses MSVC's ARM64
# __ldar*/__stlr* intrinsics, which clang doesn't provide, and Windows ARM64
# builds with MSVC.
set(OBS_CROSS_ALIASES win-x64 mac-arm64 mac-x64)

function(_obs_soldr_host_triple out)
  # Not CMAKE_HOST_SYSTEM_*: cmake/cross needs this before project(), when
  # those are not set yet.
  cmake_host_system_information(RESULT os QUERY OS_NAME)
  cmake_host_system_information(RESULT arch QUERY OS_PLATFORM)
  string(TOLOWER "${arch}" arch)
  if(arch MATCHES "^(x86_64|amd64)$")
    set(arch x86_64)
  elseif(arch MATCHES "^(aarch64|arm64)$")
    set(arch aarch64)
  else()
    message(FATAL_ERROR "soldr: no release for host processor '${arch}'")
  endif()
  if(os STREQUAL Linux)
    set(${out} ${arch}-unknown-linux-gnu PARENT_SCOPE)
  elseif(os STREQUAL macOS)
    set(${out} ${arch}-apple-darwin PARENT_SCOPE)
  elseif(os STREQUAL Windows)
    set(${out} ${arch}-pc-windows-msvc PARENT_SCOPE)
  else()
    message(FATAL_ERROR "soldr: no release for host OS '${os}'")
  endif()
endfunction()

function(obs_soldr_find out)
  if(OBS_SOLDR_EXECUTABLE AND EXISTS "${OBS_SOLDR_EXECUTABLE}")
    set(${out} "${OBS_SOLDR_EXECUTABLE}" PARENT_SCOPE)
    return()
  endif()
  find_program(OBS_SOLDR_EXECUTABLE soldr)
  if(OBS_SOLDR_EXECUTABLE)
    set(${out} "${OBS_SOLDR_EXECUTABLE}" PARENT_SCOPE)
    return()
  endif()

  _obs_soldr_host_triple(triple)
  string(REPLACE "+" "-" _obs_soldr_file_ver "${OBS_SOLDR_VERSION}")
  set(
    OBS_SOLDR_DOWNLOAD_DIR
    "${CMAKE_BINARY_DIR}/_deps/soldr-${_obs_soldr_file_ver}"
    CACHE PATH
    "Where to unpack soldr"
  )
  set(name "${_obs_soldr_archive_${triple}}")
  set(archive "${OBS_SOLDR_DOWNLOAD_DIR}/${name}")
  set(url "https://github.com/${_obs_soldr_repo}/releases/download/${_obs_soldr_tag}/${name}")
  set(_obs_download TRUE)
  if(EXISTS "${archive}")
    # A warm hit only counts when the cached bytes still match the record's
    # digest; a corrupt or stale archive is discarded and re-fetched (#8148).
    file(SHA256 "${archive}" _obs_cached_sha)
    if(_obs_cached_sha STREQUAL "${_obs_soldr_sha256_${triple}}")
      set(_obs_download FALSE)
      message(STATUS "soldr: verified cached archive ${archive}")
    else()
      message(STATUS "soldr: cached archive ${archive} failed SHA256; re-downloading")
      file(REMOVE "${archive}")
    endif()
  endif()
  if(_obs_download)
    message(STATUS "soldr: downloading ${url}")
    file(
      DOWNLOAD "${url}"
      "${archive}.part"
      EXPECTED_HASH "SHA256=${_obs_soldr_sha256_${triple}}"
      STATUS status
      TLS_VERIFY ON
    )
    list(GET status 0 code)
    if(NOT code EQUAL 0)
      file(REMOVE "${archive}.part")
      message(FATAL_ERROR "soldr: download of ${url} failed: ${status}")
    endif()
    file(RENAME "${archive}.part" "${archive}")
  endif()
  file(ARCHIVE_EXTRACT INPUT "${archive}" DESTINATION "${OBS_SOLDR_DOWNLOAD_DIR}/bin")
  find_program(OBS_SOLDR_EXECUTABLE soldr HINTS "${OBS_SOLDR_DOWNLOAD_DIR}/bin" NO_DEFAULT_PATH REQUIRED)
  set(${out} "${OBS_SOLDR_EXECUTABLE}" PARENT_SCOPE)
endfunction()

# Asks soldr which tool the cross build should use:
# `soldr cc --target <triple> --print-<what>` (soldr#2335). Those paths are the
# supported interface; soldr provisions the target's LLVM, linker and SDK on
# first use, and its install layout is never parsed here.
function(
  _obs_soldr_cc_print
  out
  soldr
  triple
  what
  workdir
)
  execute_process(
    COMMAND "${soldr}" cc --target ${triple} ${ARGN} --print-${what}
    WORKING_DIRECTORY "${workdir}"
    OUTPUT_VARIABLE value
    ERROR_VARIABLE error
    RESULT_VARIABLE result
    OUTPUT_STRIP_TRAILING_WHITESPACE
  )
  if(NOT result EQUAL 0 OR value STREQUAL "")
    message(FATAL_ERROR "soldr: `soldr cc --target ${triple} --print-${what}` failed (${result}): ${error}")
  endif()
  set(${out} "${value}" PARENT_SCOPE)
endfunction()

function(obs_soldr_cross_toolchain alias toolchain_file)
  cmake_parse_arguments(PARSE_ARGV 2 _OSCT "" DRIVER_MODE "")
  set(driver_mode "")
  if(_OSCT_DRIVER_MODE)
    set(driver_mode --driver-mode ${_OSCT_DRIVER_MODE})
  endif()
  if(NOT DEFINED _obs_cross_${alias})
    string(REPLACE ";" ", " aliases "${OBS_CROSS_ALIASES}")
    message(FATAL_ERROR "Unknown cross target '${alias}'. Use one of: ${aliases}")
  endif()
  list(GET _obs_cross_${alias} 0 triple)
  list(GET _obs_cross_${alias} 1 system)
  list(GET _obs_cross_${alias} 2 processor)

  obs_soldr_find(soldr)
  get_filename_component(source_root "${CMAKE_CURRENT_FUNCTION_LIST_DIR}/../.." ABSOLUTE)

  # Installs the pinned Rust toolchain (rust-toolchain.toml); newer soldr
  # (soldr#3805) also provisions its host build tools here.
  execute_process(COMMAND "${soldr}" toolchain prepare WORKING_DIRECTORY "${source_root}" RESULT_VARIABLE result)
  if(NOT result EQUAL 0)
    message(FATAL_ERROR "soldr: `soldr toolchain prepare` failed (${result})")
  endif()

  _obs_soldr_cc_print(cc "${soldr}" ${triple} cc "${source_root}" ${driver_mode})
  _obs_soldr_cc_print(cxx "${soldr}" ${triple} cxx "${source_root}" ${driver_mode})
  _obs_soldr_cc_print(linker "${soldr}" ${triple} linker "${source_root}" ${driver_mode})
  _obs_soldr_cc_print(sysroot "${soldr}" ${triple} sysroot "${source_root}" ${driver_mode})
  _obs_soldr_cc_print(ar "${soldr}" ${triple} ar "${source_root}" ${driver_mode})

  # CMake drives this clang in its GNU-like mode (the driver is named *-clang,
  # not clang-cl), whose static-archive rule is `ar qc`; on the MSVC targets
  # `--print-ar` is llvm-lib, which speaks lib.exe syntax (`/out:`). Use the
  # ar-CLI archiver from the same LLVM that soldr printed, and keep llvm-lib
  # for the link step that needs MSVC archives.
  set(ar_cli "${ar}")
  set(ranlib "${ar}")
  get_filename_component(ar_dir "${ar}" DIRECTORY)
  if(NOT driver_mode AND EXISTS "${ar_dir}/llvm-ar")
    set(ar_cli "${ar_dir}/llvm-ar")
    set(ranlib "${ar_cli}")
  endif()
  if(NOT driver_mode AND EXISTS "${ar_dir}/llvm-ranlib")
    set(ranlib "${ar_dir}/llvm-ranlib")
  endif()

  message(STATUS "Cross ${alias}: ${cc}, sysroot ${sysroot}")

  set(content "# Generated by cmake/common/soldr.cmake for ${alias}. Do not edit.\n")
  string(APPEND content "set(CMAKE_SYSTEM_NAME ${system})\nset(CMAKE_SYSTEM_PROCESSOR ${processor})\n")
  # soldr's driver is already targeted and carries the target's include and
  # link flags, so no -target and no hand-written SDK include list is needed.
  foreach(lang C CXX OBJC OBJCXX)
    set(compiler "${cc}")
    if(lang MATCHES "CXX$")
      set(compiler "${cxx}")
    endif()
    string(APPEND content "set(CMAKE_${lang}_COMPILER \"${compiler}\")\n")
  endforeach()
  string(APPEND content "set(CMAKE_LINKER \"${linker}\")\n")
  string(APPEND content "set(CMAKE_AR \"${ar_cli}\")\nset(CMAKE_RANLIB \"${ranlib}\")\n")
  if(driver_mode)
    # The app links. The SDK on Linux has no debug CRT, which a Debug check needs.
    string(APPEND content "set(CMAKE_TRY_COMPILE_CONFIGURATION Release)\n")
  else()
    # Compile checks only: nothing links, so CMake's compiler probes must not either.
    string(APPEND content "set(CMAKE_TRY_COMPILE_TARGET_TYPE STATIC_LIBRARY)\n")
  endif()
  if(system STREQUAL Darwin)
    string(APPEND content "set(CMAKE_OSX_SYSROOT \"${sysroot}\")\n")
    string(APPEND content "set(CMAKE_OSX_ARCHITECTURES ${processor})\n")
    string(APPEND content "set(CMAKE_OSX_DEPLOYMENT_TARGET 13.0)\n")
  else()
    # CMake's Windows-Clang platform requires a resource compiler (CMake 4.2
    # fails without one); soldr ships llvm-rc for the MSVC targets.
    _obs_soldr_cc_print(rc "${soldr}" ${triple} rc "${source_root}" ${driver_mode})
    string(APPEND content "set(CMAKE_RC_COMPILER \"${rc}\")\n")
  endif()
  string(APPEND content "set(CMAKE_FIND_ROOT_PATH \"${sysroot}\")\n")
  string(APPEND content "set(CMAKE_FIND_ROOT_PATH_MODE_PROGRAM NEVER)\n")
  # Only touch the file when its content changes: rewriting it unchanged
  # (its mtime) kept CMake resetting the cache of an existing build tree.
  file(WRITE "${toolchain_file}.new" "${content}")
  file(COPY_FILE "${toolchain_file}.new" "${toolchain_file}" ONLY_IF_DIFFERENT)
  file(REMOVE "${toolchain_file}.new")
endfunction()
