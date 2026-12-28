# The Cargo target triple for the Rust staticlib, so it matches the
# architecture CMake builds libobs for.

# obs_rust_cargo_target(<out> <is_macos> <osx_architectures>)
#
# Corrosion defaults to the host triple. On macOS a single
# CMAKE_OSX_ARCHITECTURES other than the host's (x86_64 cross-built on an
# arm64 runner, #628) needs the matching Apple triple. Empty means "keep
# Corrosion's default"; universal builds are not supported here.
function(obs_rust_cargo_target out is_macos osx_architectures)
  set(triple "")
  if(is_macos)
    if(osx_architectures STREQUAL "x86_64")
      set(triple x86_64-apple-darwin)
    elseif(osx_architectures STREQUAL "arm64")
      set(triple aarch64-apple-darwin)
    endif()
  endif()
  set(${out} "${triple}" PARENT_SCOPE)
endfunction()

# Pin a panic=abort Cargo profile for Rust staticlibs and helpers (#80, #6580,
# #8224): default `release` keeps shipping ThinLTO; Tier 2 may opt into `tier2`
# (inherits release's panic=abort, lto=off). Reject any other profile so a
# dev/unwind archive can never be linked across the C ABI.
function(obs_rust_profile)
  set(OBS_RUST_PROFILE "release" CACHE STRING "Cargo profile for Rust staticlibs (release or tier2)")
  mark_as_advanced(OBS_RUST_PROFILE)
  if(NOT OBS_RUST_PROFILE STREQUAL "release" AND NOT OBS_RUST_PROFILE STREQUAL "tier2")
    message(FATAL_ERROR "OBS_RUST_PROFILE must be 'release' or 'tier2', got '${OBS_RUST_PROFILE}'")
  endif()
endfunction()

# Corrosion's imports share a Cargo target directory. Cargo waits for its
# build lock, but soldr's no-cache preflight cannot detach cached files while
# another Cargo owns it (#1407). Order only the Cargo invocations, through
# Corrosion 0.5.2's public prebuild/build targets; native compilation stays
# parallel. Target dependencies work with MSBuild as well as Ninja/Make.
function(obs_serialize_cargo_build crate)
  string(REPLACE "-" "_" target "${crate}")
  get_property(previous GLOBAL PROPERTY OBS_PREVIOUS_CARGO_BUILD)
  if(previous)
    add_dependencies(cargo-prebuild_${target} ${previous})
  endif()
  set_property(GLOBAL PROPERTY OBS_PREVIOUS_CARGO_BUILD cargo-build_${target})
  # rustc_codegen_forge v0.2.0 rejects `-C lto` on staticlib/cdylib crates
  # ([profile.release] lto = "thin"). Pin LLVM for Corrosion release archives so
  # native Linux builds succeed under soldr's auto Forge mode (#6883, #6884).
  if(COMMAND corrosion_set_env_vars AND TARGET ${target})
    corrosion_set_env_vars(${target} "SOLDR_CODEGEN_BACKEND=llvm")
  endif()
endfunction()
