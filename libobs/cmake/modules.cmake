# libobs lib-modules (#3256, #3259, #3261): each module of libobs/build/modules.d
# compiles in its own static library, libobs-mod-<module>, the unit the
# module cache (#3262) keys, stores and relinks.
#
# The split runs once, at the end of libobs/CMakeLists.txt, after every source
# list and host file has filled libobs-objects. It moves each unity group off
# libobs-objects into its module's library and gives that library
# libobs-objects' own compile environment (definitions, options, include
# directories, features, linked libraries and language properties), so each
# group compiles with exactly the command it had before. libobs-objects keeps
# its headers, its resource file and its usage requirements (the ported
# groups no target builds take their include directories from it).
#
# Every target that links libobs-objects links each module archive too, whole
# ($<LINK_LIBRARY:WHOLE_ARCHIVE>: --whole-archive, -force_load,
# /WHOLEARCHIVE). The ported groups are not on libobs-objects (only the
# explicit C targets compile them), so this split leaves them where they are.

set(
  _LIBOBS_MODULE_PROPERTIES
  COMPILE_DEFINITIONS
  COMPILE_OPTIONS
  COMPILE_FEATURES
  INCLUDE_DIRECTORIES
  LINK_LIBRARIES
  POSITION_INDEPENDENT_CODE
  C_STANDARD
  C_STANDARD_REQUIRED
  C_EXTENSIONS
  CXX_STANDARD
  CXX_STANDARD_REQUIRED
  CXX_EXTENSIONS
  C_VISIBILITY_PRESET
  CXX_VISIBILITY_PRESET
  OBJC_VISIBILITY_PRESET
  VISIBILITY_INLINES_HIDDEN
  INTERPROCEDURAL_OPTIMIZATION
  MSVC_RUNTIME_LIBRARY
  FOLDER
)

# _libobs_read_modules(<out_names>): the module names, and for each
# _LIBOBS_MODULE_<name>_PATTERNS in the caller's scope.
function(_libobs_read_modules out_names)
  # ci/test_libobs_modules.py runs these functions with cmake -P, where the
  # module dir is passed in and there is no directory to depend on.
  if(CMAKE_SCRIPT_MODE_FILE)
    file(GLOB _module_files "${LIBOBS_MODULES_DIR}/*.json")
  else()
    file(GLOB _module_files CONFIGURE_DEPENDS "${CMAKE_CURRENT_SOURCE_DIR}/build/modules.d/*.json")
  endif()
  if(NOT _module_files)
    message(FATAL_ERROR "No libobs modules in ${CMAKE_CURRENT_SOURCE_DIR}/build/modules.d")
  endif()
  set(_names "")
  foreach(_file IN LISTS _module_files)
    if(NOT CMAKE_SCRIPT_MODE_FILE)
      set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS "${_file}")
    endif()
    get_filename_component(_name "${_file}" NAME_WE)
    file(READ "${_file}" _json)
    string(JSON _count LENGTH "${_json}" groups)
    set(_patterns "")
    if(_count GREATER 0)
      math(EXPR _last "${_count} - 1")
      foreach(_index RANGE ${_last})
        string(JSON _pattern GET "${_json}" groups ${_index})
        # fnmatch to a CMake regex: escape, then * and ? become .* and .
        string(REGEX REPLACE "([][.+^$(){}|\\\\])" "\\\\\\1" _regex "${_pattern}")
        string(REPLACE "*" ".*" _regex "${_regex}")
        string(REPLACE "?" "." _regex "${_regex}")
        list(APPEND _patterns "^${_regex}$")
      endforeach()
    endif()
    set(_LIBOBS_MODULE_${_name}_PATTERNS "${_patterns}" PARENT_SCOPE)
    list(APPEND _names "${_name}")
  endforeach()
  set(${out_names} "${_names}" PARENT_SCOPE)
endfunction()

# _libobs_module_of(<group name> <names> <out>): the module whose pattern
# matches the group; ci/test_build_groups.py guarantees exactly one.
function(_libobs_module_of group names out)
  foreach(_name IN LISTS names)
    foreach(_regex IN LISTS _LIBOBS_MODULE_${_name}_PATTERNS)
      if(group MATCHES "${_regex}")
        set(${out} "${_name}" PARENT_SCOPE)
        return()
      endif()
    endforeach()
  endforeach()
  message(FATAL_ERROR "libobs group ${group} is in no module of build/modules.d (ci/test_build_groups.py)")
endfunction()

# _libobs_module_links(<target> <links>): link <target> to <links>, except
# two kinds of target whose code the shared libraries already get once:
# - one with INTERFACE_SOURCES (OBS::obfuscate on Windows). libobs-objects
#   links it to compile its group once; a module that linked it too would
#   compile the group again ($<COMPILE_ONLY:...> still carries sources).
# - an OBJECT library (libobs-core-modules, libobs-version). A static
#   library that links one takes its objects in (#3261), and the shared
#   libraries link those objects themselves.
# Either way the DLL would define the symbols twice. The module takes only
# their include directories, definitions and options.
#
# $<TARGET_PROPERTY:...,INTERFACE_INCLUDE_DIRECTORIES> also carries the
# include directories of the IMPORTED targets behind such a link (FFmpeg
# behind libobs-objects), but as plain ones: a target that linked it gets
# them as system headers. MSVC builds with /WX and FFmpeg's libavutil
# headers warn (C4244) under /I, not under /external:I (#7279). So the
# module also takes each such imported target's directories as SYSTEM; CMake
# then passes a directory listed both ways once, as a system one.
function(_libobs_module_system_includes target link)
  get_property(_seen GLOBAL PROPERTY "_LIBOBS_MODULE_SYSTEM_SEEN:${target}")
  if("${link}" IN_LIST _seen)
    return()
  endif()
  set_property(GLOBAL APPEND PROPERTY "_LIBOBS_MODULE_SYSTEM_SEEN:${target}" "${link}")
  get_target_property(_aliased "${link}" ALIASED_TARGET)
  if(_aliased)
    set(link "${_aliased}")
  endif()
  get_target_property(_interface "${link}" INTERFACE_LINK_LIBRARIES)
  if(NOT _interface OR _interface MATCHES "-NOTFOUND$")
    return()
  endif()
  foreach(_dependency IN LISTS _interface)
    if(NOT TARGET "${_dependency}")
      continue()
    endif()
    get_target_property(_imported "${_dependency}" IMPORTED)
    get_target_property(_system "${_dependency}" SYSTEM)
    get_target_property(_no_system "${_dependency}" IMPORTED_NO_SYSTEM)
    if(_imported AND NOT _no_system AND (_system OR _system MATCHES "-NOTFOUND$"))
      target_include_directories(
        ${target}
        SYSTEM
        PRIVATE "$<TARGET_PROPERTY:${_dependency},INTERFACE_INCLUDE_DIRECTORIES>"
      )
    endif()
    _libobs_module_system_includes(${target} "${_dependency}")
  endforeach()
endfunction()

function(_libobs_module_links target links)
  set(_kept "")
  foreach(_link IN LISTS links)
    set(_sourced FALSE)
    if(TARGET "${_link}")
      get_target_property(_sources "${_link}" INTERFACE_SOURCES)
      get_target_property(_type "${_link}" TYPE)
      if((_sources AND NOT _sources MATCHES "-NOTFOUND$") OR _type STREQUAL "OBJECT_LIBRARY")
        set(_sourced TRUE)
      endif()
    endif()
    if(_sourced)
      target_include_directories(${target} PRIVATE "$<TARGET_PROPERTY:${_link},INTERFACE_INCLUDE_DIRECTORIES>")
      target_compile_definitions(${target} PRIVATE "$<TARGET_PROPERTY:${_link},INTERFACE_COMPILE_DEFINITIONS>")
      target_compile_options(${target} PRIVATE "$<TARGET_PROPERTY:${_link},INTERFACE_COMPILE_OPTIONS>")
      _libobs_module_system_includes(${target} "${_link}")
    else()
      list(APPEND _kept "${_link}")
    endif()
  endforeach()
  set_property(TARGET ${target} PROPERTY LINK_LIBRARIES "${_kept}")
endfunction()

# _libobs_module_hits(): read the module cache's hits into the caller's scope.
macro(_libobs_module_hits)
  # The module cache (#3262): ci/libobs_modules.py restore lists the modules
  # whose archive is unchanged in <dir>/hits.cmake.
  if(OBS_LIBOBS_MODULE_CACHE AND EXISTS "${OBS_LIBOBS_MODULE_CACHE}/hits.cmake")
    include("${OBS_LIBOBS_MODULE_CACHE}/hits.cmake")
    set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS "${OBS_LIBOBS_MODULE_CACHE}/hits.cmake")
  endif()
endmacro()

# _libobs_module_library(<module> <environment> <sources> <consumers...>):
# libobs-mod-<module> from <sources>, compiled with <environment>'s compile
# environment, or imported from the module cache on a hit, and linked whole
# into each consumer.
function(_libobs_module_library module environment sources)
  set(_target "libobs-mod-${module}")
  # A static archive, the unit the module cache stores (#3262). Linked
  # whole: nothing references a module's registration or callback-only
  # objects by name, and a plain archive link would drop them (#3261).
  set(_compiled ${_target})
  if(LIBOBS_MODULE_HIT_${module})
    # A cached archive: imported, not compiled (#3262). An unbuilt probe
    # keeps the module's compile commands in compile_commands.json, so
    # ci/libobs_modules.py still sees an edit to it and drops the hit.
    add_library(${_target} STATIC IMPORTED)
    set_property(TARGET ${_target} PROPERTY IMPORTED_LOCATION "${LIBOBS_MODULE_HIT_${module}}")
    message(STATUS "libobs module ${module}: restored from the module cache")
    set(_compiled ${_target}-keyprobe)
    add_library(${_compiled} OBJECT EXCLUDE_FROM_ALL ${sources})
  else()
    add_library(${_target} STATIC ${sources})
  endif()
  foreach(_property IN LISTS _LIBOBS_MODULE_PROPERTIES)
    get_target_property(_value ${environment} ${_property})
    if(_value MATCHES "-NOTFOUND$")
      continue()
    endif()
    if(_property STREQUAL "LINK_LIBRARIES")
      _libobs_module_links(${_compiled} "${_value}")
    else()
      set_property(TARGET ${_compiled} PROPERTY ${_property} "${_value}")
    endif()
  endforeach()
  # Every module links into a shared library; a shared environment (the C
  # reference) leaves POSITION_INDEPENDENT_CODE unset and implies it.
  set_property(TARGET ${_compiled} PROPERTY POSITION_INDEPENDENT_CODE TRUE)
  foreach(_consumer IN LISTS ARGN)
    target_link_libraries(${_consumer} PRIVATE "$<LINK_LIBRARY:WHOLE_ARCHIVE,${_target}>")
  endforeach()
endfunction()

# libobs_split_c_modules(<C targets...>): the groups an explicit C target
# compiles itself (the ported units' C, only libobs-c-reference and the C
# rollback build compile it) move into their module too, `ported` in
# build/modules.d, compiled with that target's own environment and linked
# whole into it. Without this the C reference recompiled every ported group
# on each Tier 2 run, outside the module cache (#7261). Call it before
# libobs_split_modules, while the C target's links are still its own.
function(libobs_split_c_modules)
  _libobs_read_modules(_names)
  _libobs_module_hits()
  foreach(_c_target IN LISTS ARGN)
    get_target_property(_sources ${_c_target} SOURCES)
    set(_kept "")
    set(_modules "")
    foreach(_source IN LISTS _sources)
      get_filename_component(_file "${_source}" NAME)
      if(NOT _source MATCHES "[<>$]" AND _file MATCHES "^libobs\\.([^+/]+)\\+\\.h\\.(c|m)$")
        _libobs_module_of("${CMAKE_MATCH_1}" "${_names}" _module)
        list(APPEND _C_SOURCES_${_module} "${_source}")
        list(APPEND _modules "${_module}")
      else()
        list(APPEND _kept "${_source}")
      endif()
    endforeach()
    list(REMOVE_DUPLICATES _modules)
    list(SORT _modules)
    foreach(_module IN LISTS _modules)
      _libobs_module_library(${_module} ${_c_target} "${_C_SOURCES_${_module}}" ${_c_target})
    endforeach()
    set_property(TARGET ${_c_target} PROPERTY SOURCES "${_kept}")
    set_property(GLOBAL APPEND PROPERTY LIBOBS_MODULE_TARGETS ${_modules})
  endforeach()
endfunction()

# libobs_split_modules(<consumers...>): move libobs-objects' groups into
# their module libraries and link those into each consumer.
function(libobs_split_modules)
  _libobs_read_modules(_names)
  _libobs_module_hits()

  get_target_property(_sources libobs-objects SOURCES)
  set(_kept "")
  set(_modules "")
  foreach(_source IN LISTS _sources)
    get_filename_component(_file "${_source}" NAME)
    if(NOT _source MATCHES "[<>$]" AND _file MATCHES "^libobs\\.([^+/]+)\\+\\.h\\.(c|m)$")
      _libobs_module_of("${CMAKE_MATCH_1}" "${_names}" _module)
      list(APPEND _LIBOBS_SOURCES_${_module} "${_source}")
      list(APPEND _modules "${_module}")
    else()
      list(APPEND _kept "${_source}")
    endif()
  endforeach()
  list(REMOVE_DUPLICATES _modules)
  list(SORT _modules)

  foreach(_module IN LISTS _modules)
    _libobs_module_library(${_module} libobs-objects "${_LIBOBS_SOURCES_${_module}}" ${ARGN})
  endforeach()
  set_property(TARGET libobs-objects PROPERTY SOURCES "${_kept}")
  # With every group moved, libobs-objects may compile nothing on a host (it
  # keeps headers, and on Windows its resource file); CMake then cannot infer
  # a linker language. It is an object library and never links itself.
  set_property(TARGET libobs-objects PROPERTY LINKER_LANGUAGE C)
  set_property(GLOBAL APPEND PROPERTY LIBOBS_MODULE_TARGETS ${_modules})
endfunction()
