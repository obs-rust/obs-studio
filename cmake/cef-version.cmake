# Which CEF versions obs-browser configures against (#3834).
#
# Our packages bundle the CEF branch CMakePresets.json pins for each platform
# (`dependencies.cef`: a default `version`, per-platform `versions`). A
# distribution package can build against its own CEF instead; the AUR
# obs-rust-git package uses Arch's `cef`. CI never tests those versions, and
# one that compiles can still hang in CefInitialize() (Arch's 152.0.6, #3739,
# #3833). So:
#
# - The pinned branch configures silently.
# - Any other CEF older than OBS_CEF_MINIMUM_VERSION fails configure.
# - Any other CEF at or above it configures with an "untested" warning.
#
# The minimum is the oldest system CEF seen working (Arch's 154.0.34). It is
# about function only: it does not say that a CEF version still gets security
# updates. Review it when the pin changes or when a newer CEF turns out to be
# incompatible. The pinned branch is exempt, so the Windows and Linux aarch64
# pin (7871, CEF 150) still configures.

include_guard(GLOBAL)

set(OBS_CEF_MINIMUM_VERSION 154.0.34)

# _obs_cef_header_versions: Read CEF's and Chromium's version from the
# cef_version.h under include_dir. Our FindCEF's CEF_INCLUDE_DIR is the
# header's own directory; Arch's and Fedora's is its parent (`include/` inside).
# Sets <prefix>_VERSION (CEF major.minor.patch) and <prefix>_BRANCH (Chromium
# build number, the CEF branch), both empty when no header is found.
function(_obs_cef_header_versions include_dir prefix)
  set(${prefix}_VERSION "")
  set(${prefix}_BRANCH "")
  foreach(candidate IN ITEMS "${include_dir}/cef_version.h" "${include_dir}/include/cef_version.h")
    if(EXISTS "${candidate}")
      file(STRINGS "${candidate}" lines REGEX "^#define (CEF_VERSION_(MAJOR|MINOR|PATCH)|CHROME_VERSION_BUILD) ")
      foreach(part IN ITEMS CEF_VERSION_MAJOR CEF_VERSION_MINOR CEF_VERSION_PATCH CHROME_VERSION_BUILD)
        set(${part} "")
        foreach(line IN LISTS lines)
          if(line MATCHES "^#define ${part}[ \t]+([0-9]+)")
            set(${part} "${CMAKE_MATCH_1}")
          endif()
        endforeach()
      endforeach()
      if(NOT CEF_VERSION_MAJOR STREQUAL "" AND NOT CEF_VERSION_MINOR STREQUAL "" AND NOT CEF_VERSION_PATCH STREQUAL "")
        set(${prefix}_VERSION "${CEF_VERSION_MAJOR}.${CEF_VERSION_MINOR}.${CEF_VERSION_PATCH}")
      endif()
      set(${prefix}_BRANCH "${CHROME_VERSION_BUILD}")
      break()
    endif()
  endforeach()
  set(${prefix}_VERSION "${${prefix}_VERSION}" PARENT_SCOPE)
  set(${prefix}_BRANCH "${${prefix}_BRANCH}" PARENT_SCOPE)
endfunction()

# _obs_cef_pinned_branch: The CEF branch presets_file pins for platform (a
# `hashes` key such as ubuntu-x86_64, macos-arm64, windows-x64).
function(_obs_cef_pinned_branch presets_file platform variable_name)
  set(${variable_name} "" PARENT_SCOPE)
  if(NOT EXISTS "${presets_file}")
    return()
  endif()
  file(READ "${presets_file}" presets)
  string(JSON presets_count LENGTH "${presets}" configurePresets)
  math(EXPR last "${presets_count}-1")
  set(pin "")
  foreach(index RANGE 0 ${last})
    string(
      JSON cef
      ERROR_VARIABLE missing
      GET "${presets}"
      configurePresets
      ${index}
      vendor
      "obsproject.com/obs-studio"
      dependencies
      cef
    )
    if(NOT missing)
      string(JSON pin GET "${cef}" version)
      string(JSON platform_pin ERROR_VARIABLE no_override GET "${cef}" versions ${platform})
      if(NOT no_override)
        set(pin "${platform_pin}")
      endif()
      break()
    endif()
  endforeach()
  set(${variable_name} "${pin}" PARENT_SCOPE)
endfunction()

# obs_cef_platform: The CMakePresets.json platform key of this build's CEF
# (the `hashes` keys: windows-x64, windows-arm64, macos-x86_64, macos-arm64,
# ubuntu-x86_64, ubuntu-aarch64). A universal macOS build uses its first
# architecture; both macOS pins are the same branch.
function(obs_cef_platform variable_name)
  if(OS_WINDOWS)
    if(CMAKE_VS_PLATFORM_NAME STREQUAL ARM64 OR CMAKE_SYSTEM_PROCESSOR MATCHES "^(ARM64|arm64|aarch64)$")
      set(platform windows-arm64)
    else()
      set(platform windows-x64)
    endif()
  elseif(OS_MACOS)
    set(architecture "${CMAKE_OSX_ARCHITECTURES}")
    if(architecture STREQUAL "")
      set(architecture "${CMAKE_HOST_SYSTEM_PROCESSOR}")
    endif()
    list(GET architecture 0 architecture)
    if(architecture STREQUAL arm64)
      set(platform macos-arm64)
    else()
      set(platform macos-x86_64)
    endif()
  else()
    if(CMAKE_SYSTEM_PROCESSOR MATCHES "^(aarch64|arm64|ARM64)$")
      set(platform ubuntu-aarch64)
    else()
      set(platform ubuntu-x86_64)
    endif()
  endif()
  set(${variable_name} "${platform}" PARENT_SCOPE)
endfunction()

# obs_check_cef_version: Fail, warn or pass the CEF whose cef_version.h is
# under include_dir, for the platform's pin in presets_file.
function(obs_check_cef_version include_dir presets_file platform)
  _obs_cef_header_versions("${include_dir}" cef)
  if(cef_VERSION STREQUAL "")
    message(
      WARNING
      "Could not read the CEF version from cef_version.h under '${include_dir}'. "
      "obs-browser is only tested with the CEF branch CMakePresets.json pins, and needs CEF ${OBS_CEF_MINIMUM_VERSION} or newer."
    )
    return()
  endif()

  _obs_cef_pinned_branch("${presets_file}" "${platform}" pinned_branch)
  if(NOT pinned_branch STREQUAL "" AND cef_BRANCH STREQUAL pinned_branch)
    message(STATUS "CEF ${cef_VERSION} (branch ${cef_BRANCH}) is the pinned CEF for ${platform}")
    return()
  endif()

  if(cef_VERSION VERSION_LESS OBS_CEF_MINIMUM_VERSION)
    message(
      FATAL_ERROR
      "CEF ${cef_VERSION} (branch ${cef_BRANCH}) is older than ${OBS_CEF_MINIMUM_VERSION}, the oldest CEF obs-browser works with "
      "(152.0.6 hangs in CefInitialize(), #3833). Build against the pinned CEF (branch ${pinned_branch} for ${platform}) "
      "or a CEF ${OBS_CEF_MINIMUM_VERSION} or newer, or configure with -DENABLE_BROWSER=OFF."
    )
  endif()

  message(
    WARNING
    "CEF ${cef_VERSION} (branch ${cef_BRANCH}) is not the pinned CEF (branch ${pinned_branch} for ${platform}), "
    "so this build uses a CEF obs-rust does not test. The pinned CEF is the recommended choice; "
    "the minimum ${OBS_CEF_MINIMUM_VERSION} only means it was seen working, not that it gets security updates."
  )
endfunction()
