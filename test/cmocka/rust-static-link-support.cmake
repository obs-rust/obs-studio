# One selection rule for standalone consumers, including interface dependencies.
include_guard(GLOBAL)

function(_obs_uses_rust_static target visited output)
  if(target STREQUAL "libobs_rust-static" OR target STREQUAL "obs-rust-private-static")
    set(${output} 1 PARENT_SCOPE)
    return()
  endif()
  if(NOT TARGET "${target}" OR target IN_LIST visited)
    set(${output} 0 PARENT_SCOPE)
    return()
  endif()
  list(APPEND visited "${target}")
  get_target_property(type "${target}" TYPE)
  # A shared library's implementation is not a standalone Rust consumer.
  if(type MATCHES "^(SHARED|MODULE)_LIBRARY$")
    set(${output} 0 PARENT_SCOPE)
    return()
  endif()
  get_target_property(links "${target}" INTERFACE_LINK_LIBRARIES)
  get_target_property(private_links "${target}" LINK_LIBRARIES)
  set(links "${links};${private_links}")
  string(REPLACE ";" "$<SEMICOLON>" condition_links "${links}")
  string(REGEX MATCHALL "[A-Za-z0-9_.+-]+(::[A-Za-z0-9_.+-]+)*" dependencies "${links}")
  list(REMOVE_DUPLICATES dependencies)
  set(conditions)
  foreach(dependency IN LISTS dependencies)
    _obs_uses_rust_static("${dependency}" "${visited}" uses_rust)
    if(NOT uses_rust STREQUAL "0")
      if(dependency IN_LIST links)
        if(uses_rust STREQUAL "1")
          set(${output} 1 PARENT_SCOPE)
          return()
        endif()
        list(APPEND conditions "${uses_rust}")
      else()
        # Evaluate conditional edges with their original owner and links, not
        # the subsequently rewritten consumer property (which would recurse).
        list(
          APPEND conditions
          "$<AND:$<IN_LIST:${dependency},$<TARGET_GENEX_EVAL:${target},${condition_links}>>,${uses_rust}>"
        )
      endif()
    endif()
  endforeach()
  if(conditions)
    list(JOIN conditions "," condition)
    set(${output} "$<OR:${condition}>" PARENT_SCOPE)
  else()
    set(${output} 0 PARENT_SCOPE)
  endif()
endfunction()

function(_obs_demand_rust_static_support)
  get_directory_property(targets BUILDSYSTEM_TARGETS)
  foreach(target IN LISTS targets)
    get_target_property(type "${target}" TYPE)
    if(NOT type STREQUAL "EXECUTABLE")
      continue()
    endif()
    get_target_property(isolated "${target}" OBS_RUST_STATIC_ISOLATED)
    if(NOT MSVC AND NOT isolated)
      continue()
    endif()
    _obs_uses_rust_static("${target}" "" uses_rust)
    if(uses_rust STREQUAL "0")
      continue()
    endif()
    get_target_property(sources "${target}" SOURCES)
    set(adapters)
    set(fixture_sources)
    foreach(source IN LISTS sources)
      if(source MATCHES "-link-(support|stubs?)\\.c$" OR source MATCHES "^\\$<TARGET_OBJECTS:obs-test-support-[^>]+>$")
        list(APPEND adapters "${source}")
        if(NOT uses_rust STREQUAL "1")
          list(APPEND fixture_sources "$<$<NOT:${uses_rust}>:${source}>")
        endif()
      else()
        list(APPEND fixture_sources "${source}")
      endif()
    endforeach()
    if(NOT adapters)
      continue()
    endif()
    # Preserve the fixture's definitions, source properties and header order.
    # Each adapter remains an independent member; unrelated runtime callbacks
    # must not select Rust objects or DLL imports in an isolated fixture.
    set(local_support "${target}-rust-static-support")
    add_library("${local_support}" STATIC EXCLUDE_FROM_ALL ${adapters})
    set_target_properties("${local_support}" PROPERTIES UNITY_BUILD OFF)
    foreach(
      property
      IN
      ITEMS
        COMPILE_DEFINITIONS
        COMPILE_OPTIONS
        COMPILE_FLAGS
        COMPILE_FEATURES
        INCLUDE_DIRECTORIES
        SYSTEM_INCLUDE_DIRECTORIES
        C_STANDARD
        C_STANDARD_REQUIRED
        C_EXTENSIONS
        MSVC_RUNTIME_LIBRARY
        MSVC_DEBUG_INFORMATION_FORMAT
    )
      get_target_property(value "${target}" "${property}")
      if(NOT value MATCHES "-NOTFOUND$")
        set_property(TARGET "${local_support}" PROPERTY "${property}" "${value}")
      endif()
    endforeach()
    get_target_property(links "${target}" LINK_LIBRARIES)
    target_link_libraries("${local_support}" PRIVATE "$<COMPILE_ONLY:${links}>")
    # Fixture-owned recording adapters precede the generic fallback archive.
    if(uses_rust STREQUAL "1")
      list(INSERT links 1 "${local_support}")
    else()
      list(INSERT links 1 "$<${uses_rust}:${local_support}>")
    endif()
    set_property(TARGET "${target}" PROPERTY LINK_LIBRARIES "${links}")
    set_property(TARGET "${target}" PROPERTY SOURCES "${fixture_sources}")
  endforeach()
endfunction()

function(_obs_finalize_rust_static_dead_stripping)
  set(_obs_real_msvc FALSE)
  if(MSVC AND (CMAKE_C_COMPILER_ID STREQUAL "MSVC" OR CMAKE_C_SIMULATE_ID STREQUAL "MSVC"))
    set(_obs_real_msvc TRUE)
  endif()
  get_directory_property(targets BUILDSYSTEM_TARGETS)
  set(_obs_consumers)
  set(_obs_support_libs)
  set(_obs_all_static_libs)
  foreach(target IN LISTS targets)
    get_target_property(type "${target}" TYPE)
    if(NOT type STREQUAL "EXECUTABLE")
      continue()
    endif()
    get_target_property(uses_rust "${target}" _OBS_USES_RUST_STATIC_COND)
    if(NOT uses_rust OR uses_rust MATCHES "-NOTFOUND$")
      _obs_uses_rust_static("${target}" "" uses_rust)
    endif()
    if(uses_rust STREQUAL "0")
      continue()
    endif()
    list(APPEND _obs_consumers "${target}")
    set_property(TARGET "${target}" PROPERTY _OBS_USES_RUST_STATIC_COND "${uses_rust}")
    get_target_property(links "${target}" LINK_LIBRARIES)
    if(links)
      foreach(link IN LISTS links)
        if(
          TARGET "${link}"
          AND NOT link STREQUAL "libobs_rust-static"
          AND NOT link STREQUAL "obs-rust-private-static"
          AND NOT link STREQUAL "obs-rust-dead-seam-guard"
        )
          get_target_property(link_aliased "${link}" ALIASED_TARGET)
          if(link_aliased)
            continue()
          endif()
          get_target_property(link_type "${link}" TYPE)
          get_target_property(link_imported "${link}" IMPORTED)
          get_target_property(link_dir "${link}" SOURCE_DIR)
          if(link_type STREQUAL "STATIC_LIBRARY" AND NOT link_imported AND link_dir STREQUAL CMAKE_CURRENT_SOURCE_DIR)
            list(APPEND _obs_all_static_libs "${link}")
            if(NOT link MATCHES "-rust-static-support$")
              list(APPEND _obs_support_libs "${link}")
            endif()
          endif()
        endif()
      endforeach()
    endif()
  endforeach()
  if(NOT _obs_consumers)
    return()
  endif()
  list(REMOVE_DUPLICATES _obs_all_static_libs)
  list(REMOVE_DUPLICATES _obs_support_libs)

  # Standalone C hotkey tests compile C `obs-hotkey-*.c.h` sources under a
  # private `-Dobs=...` core while redirecting specific entrypoints to Rust
  # `*_request` shims. Prefix their un-redirected C hotkey symbols so merged
  # `obs-hotkey` Rust archive members cannot collide on duplicate definitions
  # (#5975).
  set(_obs_hotkey_ns_header "${CMAKE_CURRENT_FUNCTION_LIST_DIR}/hotkey-test-c-namespace.h")
  if(EXISTS "${_obs_hotkey_ns_header}")
    foreach(target IN LISTS _obs_consumers)
      get_target_property(_obs_defs "${target}" COMPILE_DEFINITIONS)
      if(
        _obs_defs
        AND
          _obs_defs
            MATCHES
            "obs_hotkey_(inject_entry|background_press|background_control|background_trigger|unregister_entry)_request"
      )
        set(_obs_ns_targets "${target}")
        if(TARGET "${target}-rust-static-support")
          list(APPEND _obs_ns_targets "${target}-rust-static-support")
        endif()
        foreach(_ns_target IN LISTS _obs_ns_targets)
          get_target_property(_ns_pch "${_ns_target}" PRECOMPILE_HEADERS)
          if(_obs_real_msvc AND _ns_pch)
            # The VS generator parses the unity PCH (which declares the hotkey
            # functions via obs-internal.h) before a /FI header, leaving the
            # renamed calls undeclared (C4013, #6102). Put the renames first
            # inside the PCH itself.
            set_property(TARGET "${_ns_target}" PROPERTY PRECOMPILE_HEADERS "${_obs_hotkey_ns_header}" ${_ns_pch})
          elseif(_obs_real_msvc)
            target_compile_options("${_ns_target}" PRIVATE "/FI${_obs_hotkey_ns_header}")
          else()
            target_compile_options("${_ns_target}" PRIVATE -include "${_obs_hotkey_ns_header}")
          endif()
        endforeach()
      endif()
    endforeach()
  endif()

  if(_obs_real_msvc)
    # The public util/c99defs.h stays untouched: a test-only force-included
    # header redefines EXPORT as empty for these standalone links (#6102).
    set(_obs_no_export_header "${CMAKE_CURRENT_FUNCTION_LIST_DIR}/static-test-no-export.h")
    # Define UCRT's inline snprintf in a linked object so cmocka.lib's import
    # never claims it ahead of jansson's COMDAT copies (LNK2005, #6102).
    set(_obs_snprintf_anchor "${CMAKE_CURRENT_FUNCTION_LIST_DIR}/msvc-snprintf-anchor.c")
    # Emit per-function COMDATs (/Gy) and suppress DLL /EXPORT directives in
    # standalone test executables and their C support archives so /OPT:REF
    # discards unreachable siblings cleanly (#5975).
    foreach(lib IN LISTS _obs_all_static_libs)
      target_compile_options("${lib}" PRIVATE /Gy)
      target_compile_options("${lib}" PRIVATE "/FI${_obs_no_export_header}")
    endforeach()
    # The guard reads COFF symbol tables; /GL objects have none, so their
    # undefined seams would get no stub (LNK2001). Keep these links non-IPO
    # even where a preset turns OBS_RELWITHDEBINFO_IPO on.
    foreach(lib IN LISTS _obs_all_static_libs _obs_consumers)
      set_target_properties(
        "${lib}"
        PROPERTIES
          INTERPROCEDURAL_OPTIMIZATION OFF
          INTERPROCEDURAL_OPTIMIZATION_RELEASE OFF
          INTERPROCEDURAL_OPTIMIZATION_RELWITHDEBINFO OFF
          INTERPROCEDURAL_OPTIMIZATION_MINSIZEREL OFF
      )
    endforeach()
    set(_obs_guard_target "")
    set(_obs_guard_script "${CMAKE_CURRENT_FUNCTION_LIST_DIR}/windows_dead_seam_guard.py")
    if(TARGET libobs_rust-static)
      get_target_property(_obs_rust_static_type libobs_rust-static TYPE)
      if(_obs_rust_static_type STREQUAL "STATIC_LIBRARY")
        if(DEFINED _obs_guard_python AND NOT EXISTS "${_obs_guard_python}")
          unset(_obs_guard_python CACHE)
        endif()
        find_program(_obs_guard_python NAMES python3 python REQUIRED)
        # Resolve ephemeral uv venv symlinks to the underlying interpreter so
        # warm Ninja trees keep working after the configuring uv process exits.
        file(REAL_PATH "${_obs_guard_python}" _obs_guard_python_real)
        if(NOT TARGET obs-rust-dead-seam-guard)
          set(_obs_guard_lib "${CMAKE_CURRENT_BINARY_DIR}/obs_rust_dead_seam_guard.lib")
          set(_obs_guard_args --archive "$<TARGET_FILE:libobs_rust-static>")
          set(_obs_guard_deps "$<TARGET_FILE:libobs_rust-static>" "${_obs_guard_script}")
          foreach(lib IN LISTS _obs_support_libs)
            list(APPEND _obs_guard_args --archive "$<TARGET_FILE:${lib}>")
            list(APPEND _obs_guard_deps "$<TARGET_FILE:${lib}>")
          endforeach()
          add_custom_command(
            OUTPUT "${_obs_guard_lib}"
            COMMAND
              "${_obs_guard_python_real}" "${_obs_guard_script}" generate ${_obs_guard_args} --output
              "${_obs_guard_lib}"
            DEPENDS ${_obs_guard_deps}
            COMMENT "Generating Windows dead-seam guard archive for standalone Rust tests"
            VERBATIM
          )
          add_custom_target(obs-rust-dead-seam-guard-gen DEPENDS "${_obs_guard_lib}")
          if(TARGET cargo-build_libobs_rust)
            add_dependencies(obs-rust-dead-seam-guard-gen cargo-build_libobs_rust)
          endif()
          foreach(lib IN LISTS _obs_support_libs)
            add_dependencies(obs-rust-dead-seam-guard-gen "${lib}")
          endforeach()
          add_library(obs-rust-dead-seam-guard STATIC IMPORTED)
          set_target_properties(obs-rust-dead-seam-guard PROPERTIES IMPORTED_LOCATION "${_obs_guard_lib}")
          add_dependencies(obs-rust-dead-seam-guard obs-rust-dead-seam-guard-gen)
        endif()
        set(_obs_guard_target obs-rust-dead-seam-guard)
      endif()
    endif()
    foreach(target IN LISTS _obs_consumers)
      get_target_property(uses_rust "${target}" _OBS_USES_RUST_STATIC_COND)
      target_compile_options("${target}" PRIVATE /Gy)
      target_compile_options("${target}" PRIVATE "/FI${_obs_no_export_header}")
      if(uses_rust STREQUAL "1")
        target_sources("${target}" PRIVATE "${_obs_snprintf_anchor}")
        target_link_options("${target}" PRIVATE /INCREMENTAL:NO /OPT:REF)
        if(_obs_guard_target)
          target_link_libraries("${target}" PRIVATE "${_obs_guard_target}")
        endif()
      else()
        target_sources("${target}" PRIVATE "$<${uses_rust}:${_obs_snprintf_anchor}>")
        target_link_options("${target}" PRIVATE "$<${uses_rust}:/INCREMENTAL:NO>" "$<${uses_rust}:/OPT:REF>")
        if(_obs_guard_target)
          target_link_libraries("${target}" PRIVATE "$<${uses_rust}:${_obs_guard_target}>")
        endif()
      endif()
      if(_obs_guard_target)
        add_custom_command(
          TARGET "${target}"
          POST_BUILD
          COMMAND "${_obs_guard_python_real}" "${_obs_guard_script}" verify "$<TARGET_FILE:${target}>"
          COMMENT "Verifying no live unresolved Rust seam symbols in $<TARGET_FILE_NAME:${target}>"
          VERBATIM
        )
      endif()
    endforeach()
  elseif(APPLE OR OS_MACOS)
    foreach(lib IN LISTS _obs_all_static_libs)
      target_compile_options("${lib}" PRIVATE -ffunction-sections -fdata-sections)
    endforeach()
    foreach(target IN LISTS _obs_consumers)
      get_target_property(uses_rust "${target}" _OBS_USES_RUST_STATIC_COND)
      target_compile_options("${target}" PRIVATE -ffunction-sections -fdata-sections)
      if(uses_rust STREQUAL "1")
        target_link_options("${target}" PRIVATE -Wl,-dead_strip)
      else()
        target_link_options("${target}" PRIVATE "$<${uses_rust}:-Wl,-dead_strip>")
      endif()
    endforeach()
  elseif(NOT MSVC)
    # On ELF, standalone tests that link both `libobs_rust-static` and the
    # `OBS::libobs` DSO pull merged Rust CGU archive members whose unreachable
    # siblings share public names with `libobs.so`. GNU ld.bfd promotes those
    # siblings to `.dynsym` GC roots even under `--gc-sections` and
    # `--exclude-libs=ALL`, turning dead seam calls into link errors. Linking
    # with `ld.lld` (bundled in the Rust toolchain or on PATH) plus
    # `--exclude-libs=ALL` keeps static archive symbols out of `.dynsym` so
    # `--gc-sections` discards unreachable siblings cleanly while preserving
    # live DSO/test symbol resolution and real undefined-symbol errors (#5975).
    set(_obs_elf_link_flags -Wl,--gc-sections)
    set(_obs_elf_gcc_ld_dir "")
    if(DEFINED Rust_COMPILER_CACHED AND EXISTS "${Rust_COMPILER_CACHED}")
      file(REAL_PATH "${Rust_COMPILER_CACHED}" _obs_rustc_real)
      get_filename_component(_obs_rustc_bin_dir "${_obs_rustc_real}" DIRECTORY)
      get_filename_component(_obs_rustc_sysroot "${_obs_rustc_bin_dir}" DIRECTORY)
      if(
        DEFINED Rust_DEFAULT_HOST_TARGET
        AND EXISTS "${_obs_rustc_sysroot}/lib/rustlib/${Rust_DEFAULT_HOST_TARGET}/bin/gcc-ld/ld.lld"
      )
        set(_obs_elf_gcc_ld_dir "${_obs_rustc_sysroot}/lib/rustlib/${Rust_DEFAULT_HOST_TARGET}/bin/gcc-ld")
      else()
        file(GLOB _obs_elf_lld_candidates "${_obs_rustc_sysroot}/lib/rustlib/*/bin/gcc-ld/ld.lld")
        if(_obs_elf_lld_candidates)
          list(GET _obs_elf_lld_candidates 0 _obs_elf_lld_first)
          get_filename_component(_obs_elf_gcc_ld_dir "${_obs_elf_lld_first}" DIRECTORY)
        else()
          execute_process(
            COMMAND "${Rust_COMPILER_CACHED}" --print sysroot
            OUTPUT_VARIABLE _obs_rustc_sysroot_out
            OUTPUT_STRIP_TRAILING_WHITESPACE
            RESULT_VARIABLE _obs_rustc_sysroot_rc
            ERROR_QUIET
          )
          if(_obs_rustc_sysroot_rc EQUAL 0 AND _obs_rustc_sysroot_out)
            file(GLOB _obs_elf_lld_candidates "${_obs_rustc_sysroot_out}/lib/rustlib/*/bin/gcc-ld/ld.lld")
            if(_obs_elf_lld_candidates)
              list(GET _obs_elf_lld_candidates 0 _obs_elf_lld_first)
              get_filename_component(_obs_elf_gcc_ld_dir "${_obs_elf_lld_first}" DIRECTORY)
            endif()
          endif()
        endif()
      endif()
    endif()
    if(NOT _obs_elf_gcc_ld_dir)
      find_program(_obs_elf_lld_bin NAMES ld.lld)
      if(_obs_elf_lld_bin)
        get_filename_component(_obs_elf_gcc_ld_dir "${_obs_elf_lld_bin}" DIRECTORY)
      endif()
    endif()
    if(_obs_elf_gcc_ld_dir)
      list(PREPEND _obs_elf_link_flags "-B${_obs_elf_gcc_ld_dir}" -fuse-ld=lld)
      list(APPEND _obs_elf_link_flags -Wl,--exclude-libs=ALL)
    endif()
    foreach(lib IN LISTS _obs_all_static_libs)
      target_compile_options("${lib}" PRIVATE -ffunction-sections -fdata-sections)
    endforeach()
    foreach(target IN LISTS _obs_consumers)
      get_target_property(uses_rust "${target}" _OBS_USES_RUST_STATIC_COND)
      target_compile_options("${target}" PRIVATE -ffunction-sections -fdata-sections)
      if(uses_rust STREQUAL "1")
        target_link_options("${target}" PRIVATE ${_obs_elf_link_flags})
      else()
        set(_obs_elf_cond_flags)
        foreach(_flag IN LISTS _obs_elf_link_flags)
          list(APPEND _obs_elf_cond_flags "$<${uses_rust}:${_flag}>")
        endforeach()
        target_link_options("${target}" PRIVATE ${_obs_elf_cond_flags})
      endif()
    endforeach()
  endif()
endfunction()

function(obs_rust_static_consumers support native_owner)
  if(MSVC AND TARGET OBS::libobs AND NOT TARGET obs-rust-static-headers)
    # A standalone Rust executable must use one allocator/logger implementation.
    # Keep the core's header requirements without its competing DLL imports.
    add_library(obs-rust-static-headers INTERFACE)
    foreach(
      property
      IN
      ITEMS INCLUDE_DIRECTORIES SYSTEM_INCLUDE_DIRECTORIES COMPILE_DEFINITIONS COMPILE_OPTIONS COMPILE_FEATURES
    )
      get_target_property(value OBS::libobs INTERFACE_${property})
      if(value)
        set_property(TARGET obs-rust-static-headers PROPERTY INTERFACE_${property} "${value}")
      endif()
    endforeach()
  endif()
  set(_obs_rescan_supported FALSE)
  if(NOT MSVC AND (CMAKE_C_LINK_GROUP_USING_RESCAN_SUPPORTED OR CMAKE_LINK_GROUP_USING_RESCAN_SUPPORTED))
    set(_obs_rescan_supported TRUE)
  endif()
  # On ELF, DSO-first tests (`OBS::libobs` before `libobs_rust-static`) expect
  # public `libobs.so` symbols to resolve from the DSO and only private/hidden
  # Rust shims to come from the static archive. With Cargo's default release
  # codegen-units, an extracted CGU `.o` can also carry public siblings (e.g.
  # `obs_scene_add`, `obs_source_create`, `obs_source_release`) which would
  # preempt `libobs.so` and pull in unexported internal C seams. Localize
  # `libobs.so`-exported symbols in a derived private archive for those
  # DSO-first consumers so live public calls stay bound to `libobs.so` and
  # dead archive siblings are garbage-collected (#5975).
  if(_obs_rescan_supported AND NOT APPLE AND NOT OS_MACOS AND TARGET OBS::libobs AND TARGET libobs_rust-static)
    get_target_property(_obs_dso_type OBS::libobs TYPE)
    get_target_property(_obs_rust_type libobs_rust-static TYPE)
    if(_obs_dso_type STREQUAL "SHARED_LIBRARY" AND _obs_rust_type STREQUAL "STATIC_LIBRARY")
      find_program(_obs_nm_tool NAMES nm)
      find_program(_obs_objcopy_tool NAMES objcopy)
      if(_obs_nm_tool AND _obs_objcopy_tool AND NOT TARGET obs-rust-private-static)
        set(_obs_private_exports "${CMAKE_CURRENT_BINARY_DIR}/obs_libobs_dso_exports.txt")
        set(_obs_private_lib "${CMAKE_CURRENT_BINARY_DIR}/libobs_rust_private.a")
        add_custom_command(
          OUTPUT "${_obs_private_lib}"
          COMMAND
            /bin/sh -c
            "\"$1\" -D --defined-only \"$2\" | awk 'NF>=3 && $2!=\"U\" { sub(/@.*/, \"\", $3); print $3 }' | sort -u > \"$4\" && if [ -s \"$4\" ]; then \"$5\" --localize-symbols=\"$4\" \"$3\" \"$6\"; else cp \"$3\" \"$6\"; fi"
            _ "${_obs_nm_tool}" "$<TARGET_FILE:OBS::libobs>" "$<TARGET_FILE:libobs_rust-static>"
            "${_obs_private_exports}" "${_obs_objcopy_tool}" "${_obs_private_lib}"
          DEPENDS "$<TARGET_FILE:OBS::libobs>" "$<TARGET_FILE:libobs_rust-static>"
          COMMENT "Localizing libobs.so-exported symbols in private Rust test archive"
          VERBATIM
        )
        add_custom_target(obs-rust-private-static-gen DEPENDS "${_obs_private_lib}")
        if(TARGET cargo-build_libobs_rust)
          add_dependencies(obs-rust-private-static-gen cargo-build_libobs_rust)
        endif()
        get_target_property(_obs_rust_imported libobs_rust-static IMPORTED)
        if(NOT _obs_rust_imported)
          add_dependencies(obs-rust-private-static-gen libobs_rust-static)
        endif()
        get_target_property(_obs_dso_real OBS::libobs ALIASED_TARGET)
        if(NOT _obs_dso_real)
          set(_obs_dso_real OBS::libobs)
        endif()
        get_target_property(_obs_dso_imported "${_obs_dso_real}" IMPORTED)
        if(NOT _obs_dso_imported)
          add_dependencies(obs-rust-private-static-gen "${_obs_dso_real}")
        endif()
        add_library(obs-rust-private-static STATIC IMPORTED)
        set_target_properties(obs-rust-private-static PROPERTIES IMPORTED_LOCATION "${_obs_private_lib}")
        add_dependencies(obs-rust-private-static obs-rust-private-static-gen)
        foreach(_prop IN ITEMS INTERFACE_LINK_LIBRARIES INTERFACE_LINK_OPTIONS INTERFACE_LINK_DIRECTORIES)
          get_target_property(_val libobs_rust-static ${_prop})
          if(_val)
            set_property(TARGET obs-rust-private-static PROPERTY ${_prop} "${_val}")
          endif()
        endforeach()
      endif()
    endif()
  endif()
  if(NOT TARGET obs-rust-private-static)
    # Real C adapters call back into Rust. Retain that return edge so ELF archive
    # selection searches Rust again after extracting a lazy support member.
    target_link_libraries("${support}" PRIVATE libobs_rust-static)
  endif()
  if(TARGET "${native_owner}")
    # Inherit the owner's full native closure, including host-selected libraries
    # and their transitive interfaces. Never copy GObject/Jansson lists per test.
    target_link_libraries("${support}" PRIVATE "${native_owner}")
  endif()
  get_directory_property(targets BUILDSYSTEM_TARGETS)
  foreach(target IN LISTS targets)
    get_target_property(type "${target}" TYPE)
    if(NOT type STREQUAL "EXECUTABLE")
      continue()
    endif()
    _obs_uses_rust_static("${target}" "" uses_rust)
    if(NOT uses_rust STREQUAL "0")
      # Record before appending LINK_GROUP:RESCAN so deferred link-option
      # wiring does not embed LINK_GROUP inside target_link_options genexes.
      set_property(TARGET "${target}" PROPERTY _OBS_USES_RUST_STATIC_COND "${uses_rust}")
      get_target_property(links "${target}" LINK_LIBRARIES)
      if(MSVC AND TARGET obs-rust-static-headers)
        set(provider_links)
        foreach(link IN LISTS links)
          if(link MATCHES "^(OBS::libobs|libobs)$")
            if(uses_rust STREQUAL "1")
              list(APPEND provider_links obs-rust-static-headers)
            else()
              list(APPEND provider_links "$<IF:${uses_rust},obs-rust-static-headers,${link}>")
            endif()
          else()
            list(APPEND provider_links "${link}")
          endif()
        endforeach()
        set(links "${provider_links}")
      endif()
      set(_target_rust_lib libobs_rust-static)
      if(TARGET obs-rust-private-static AND uses_rust STREQUAL "1")
        list(FIND links "OBS::libobs" _obs_dso_idx)
        if(_obs_dso_idx EQUAL -1)
          list(FIND links "libobs" _obs_dso_idx)
        endif()
        list(FIND links "libobs_rust-static" _obs_rust_idx)
        if(_obs_dso_idx GREATER -1 AND _obs_rust_idx GREATER _obs_dso_idx)
          set(_target_rust_lib obs-rust-private-static)
          list(TRANSFORM links REPLACE "^libobs_rust-static$" "obs-rust-private-static")
        endif()
      endif()
      set(support_link "${support}")
      if(_obs_rescan_supported)
        # Resolve the complete Rust/C callback component, including newly extracted
        # members that introduce another callback in the opposite direction.
        # Keep the direct support edge visible to existing graph assertions. CMake
        # replaces its non-group occurrence with this same group during generation.
        set(_rescan_members "${_target_rust_lib}")
        set(_rescan_tail)
        foreach(_link IN LISTS links)
          if(TARGET "${_link}" AND _link MATCHES "^obs-rust-test-")
            if(_link STREQUAL "obs-rust-test-stubs-link-support")
              list(APPEND _rescan_tail "${_link}")
            else()
              list(APPEND _rescan_members "${_link}")
            endif()
          endif()
        endforeach()
        list(APPEND _rescan_members "${support}" ${_rescan_tail})
        list(REMOVE_DUPLICATES _rescan_members)
        list(JOIN _rescan_members "," _rescan_csv)
        set(support_link "${support};$<LINK_GROUP:RESCAN,${_rescan_csv}>")
      endif()
      # Resolve static allocators/parser/logging before OBS's DLL import members.
      # An indirect consumer also needs this explicit first provider.
      if(uses_rust STREQUAL "1")
        if(MSVC)
          list(REMOVE_ITEM links libobs_rust-static)
          set(links "libobs_rust-static;${support};${links}")
        elseif(NOT "${_target_rust_lib}" IN_LIST links)
          # Preserve intentional ELF/Darwin DSO selection. Make an indirect
          # Rust edge explicit before support so the archive is searched first.
          list(APPEND links "${_target_rust_lib}")
        endif()
        if(MSVC)
          set_property(TARGET "${target}" PROPERTY LINK_LIBRARIES "${links}")
        else()
          set_property(TARGET "${target}" PROPERTY LINK_LIBRARIES "${links};${support_link}")
        endif()
      else()
        if(MSVC)
          set(links "$<${uses_rust}:libobs_rust-static>;$<${uses_rust}:${support}>;${links}")
        else()
          set(links "${links};$<${uses_rust}:${_target_rust_lib}>")
        endif()
        if(MSVC)
          set_property(TARGET "${target}" PROPERTY LINK_LIBRARIES "${links}")
        else()
          set_property(TARGET "${target}" PROPERTY LINK_LIBRARIES "${links};$<${uses_rust}:${support_link}>")
        endif()
      endif()
    endif()
  endforeach()
  # Run after every legacy deferred fragment has supplied its real adapters.
  # Non-MSVC fixtures opt in when they must exclude a shared implementation.
  cmake_language(DEFER CALL _obs_demand_rust_static_support)
  cmake_language(DEFER CALL _obs_finalize_rust_static_dead_stripping)
endfunction()

# Shared by the complete cmocka project and independent graph fixture projects.
function(obs_add_rust_static_support root native_owner)
  if(NOT DEFINED OS_WINDOWS)
    set(OS_WINDOWS "${WIN32}")
  endif()
  if(NOT TARGET video_info_query_link_support)
    file(READ "${root}/test/cmocka/build/rust-static-support.json" manifest)
    string(JSON count LENGTH "${manifest}" sources)
    math(EXPR last "${count} - 1")
    set(sources)
    foreach(index RANGE ${last})
      string(JSON source GET "${manifest}" sources ${index})
      list(APPEND sources "${root}/${source}")
    endforeach()
    string(JSON platforms ERROR_VARIABLE missing LENGTH "${manifest}" platform_sources)
    if(NOT missing AND platforms GREATER 0)
      math(EXPR platform_last "${platforms} - 1")
      foreach(index RANGE ${platform_last})
        string(JSON fact MEMBER "${manifest}" platform_sources ${index})
        if(${fact})
          string(JSON count LENGTH "${manifest}" platform_sources "${fact}")
          math(EXPR last "${count} - 1")
          foreach(member RANGE ${last})
            string(JSON source GET "${manifest}" platform_sources "${fact}" ${member})
            list(APPEND sources "${root}/${source}")
          endforeach()
        endif()
      endforeach()
    endif()
    set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS "${root}/test/cmocka/build/rust-static-support.json")
    add_library(video_info_query_link_support STATIC ${sources})
    target_include_directories(
      video_info_query_link_support
      PRIVATE "${root}" "${root}/libobs" "${CMAKE_BINARY_DIR}/config"
    )
    if(TARGET OBS::libobs)
      target_include_directories(
        video_info_query_link_support
        PRIVATE "$<TARGET_PROPERTY:OBS::libobs,INTERFACE_INCLUDE_DIRECTORIES>"
      )
    endif()
    target_link_libraries(
      video_info_query_link_support
      PRIVATE OBS::caption Uthash::Uthash $<$<PLATFORM_ID:Windows>:OBS::w32-pthreads>
    )
  endif()
  obs_rust_static_consumers(video_info_query_link_support "${native_owner}")
endfunction()

function(obs_rust_static_fixture_support root)
  # Real archive replays need the same owners as the full project. Configuration
  # models with an INTERFACE placeholder keep their dependency-free contract.
  if(
    NOT CMAKE_C_COMPILER_LOADED
    OR NOT TARGET libobs_rust-static
    OR TARGET OBS::libobs-native-dependencies
    OR OBS_CROSS_TIER2
  )
    return()
  endif()
  get_target_property(type libobs_rust-static TYPE)
  get_target_property(archive libobs_rust-static IMPORTED_LOCATION)
  if(NOT type STREQUAL "STATIC_LIBRARY" OR NOT EXISTS "${archive}")
    return()
  endif()
  get_directory_property(targets BUILDSYSTEM_TARGETS)
  set(has_consumer FALSE)
  foreach(target IN LISTS targets)
    get_target_property(type "${target}" TYPE)
    if(type STREQUAL "EXECUTABLE")
      _obs_uses_rust_static("${target}" "" uses_rust)
      if(NOT uses_rust STREQUAL "0")
        set(has_consumer TRUE)
      endif()
    endif()
  endforeach()
  if(NOT has_consumer)
    return()
  endif()
  list(APPEND CMAKE_MODULE_PATH "${root}/cmake/finders")
  if(NOT TARGET OBS::caption)
    add_subdirectory("${root}/deps/libcaption" "${CMAKE_BINARY_DIR}/rust-static-caption")
  endif()
  find_package(Uthash REQUIRED)
  find_package(SIMDe REQUIRED)
  find_package(jansson REQUIRED)
  find_package(ZLIB REQUIRED)
  find_package(Threads REQUIRED)
  find_package(
    FFmpeg
    REQUIRED
    COMPONENTS avcodec avformat avutil swscale swresample
  )
  add_library(obs-rust-static-fixture-native INTERFACE)
  add_library(OBS::libobs-native-dependencies ALIAS obs-rust-static-fixture-native)
  target_link_libraries(
    obs-rust-static-fixture-native
    INTERFACE
      OBS::caption
      Uthash::Uthash
      SIMDe::SIMDe
      jansson::jansson
      ZLIB::ZLIB
      Threads::Threads
      FFmpeg::avcodec
      FFmpeg::avformat
      FFmpeg::avutil
      FFmpeg::swscale
      FFmpeg::swresample
      ${CMAKE_DL_LIBS}
  )
  if(CMAKE_SYSTEM_NAME STREQUAL "Linux")
    find_package(LibUUID REQUIRED)
    find_package(Gio QUIET)
    target_link_libraries(obs-rust-static-fixture-native INTERFACE LibUUID::LibUUID m rt util)
    if(TARGET gio::gio)
      target_link_libraries(obs-rust-static-fixture-native INTERFACE gio::gio)
    endif()
  endif()
  target_link_libraries(libobs_rust-static INTERFACE OBS::libobs-native-dependencies)
  obs_add_rust_static_support("${root}" OBS::libobs-native-dependencies)
endfunction()
