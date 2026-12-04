# Keep the real private adapter available to standalone Rust-static tests.
function(_output_enum_types_with_protocol_link_support)
  get_directory_property(_targets BUILDSYSTEM_TARGETS)
  foreach(_target IN LISTS _targets)
    get_target_property(_links ${_target} LINK_LIBRARIES)
    if(_target MATCHES "^test_" AND "libobs_rust-static" IN_LIST _links)
      get_target_property(_sources ${_target} SOURCES)
      set(_adapter "${CMAKE_CURRENT_SOURCE_DIR}/output-enum-types-with-protocol-link-support.c")
      if(NOT _adapter IN_LIST _sources)
        target_sources(${_target} PRIVATE "${_adapter}")
        # Match the native graph: this adapter calls the existing core-pointer seam.
        set(_core_seam "${CMAKE_CURRENT_SOURCE_DIR}/core-texture-activity-link-stubs.c")
        if(NOT _core_seam IN_LIST _sources)
          target_sources(${_target} PRIVATE "${_core_seam}")
        endif()
        target_include_directories(${_target} PRIVATE "${CMAKE_SOURCE_DIR}" "${CMAKE_SOURCE_DIR}/libobs")
        target_link_libraries(
          ${_target}
          PRIVATE OBS::caption Uthash::Uthash "$<$<PLATFORM_ID:Windows>:OBS::w32-pthreads>"
        )
      endif()
    endif()
  endforeach()
endfunction()
cmake_language(DEFER CALL _output_enum_types_with_protocol_link_support)
