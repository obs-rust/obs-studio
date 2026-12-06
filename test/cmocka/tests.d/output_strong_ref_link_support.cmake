# Rust archive members can bring output strong-reference shims into unrelated step
# fixtures. Keep the real adapter in an archive so its C-global references stay
# unselected unless the shim is actually used, never a placeholder control.
function(_output_strong_ref_link_support)
  get_directory_property(_targets BUILDSYSTEM_TARGETS)
  foreach(_target IN LISTS _targets)
    get_target_property(_links ${_target} LINK_LIBRARIES)
    if(_target MATCHES "^test_" AND "libobs_rust-static" IN_LIST _links)
      if(NOT TARGET obs-output-strong-ref-link-support)
        add_library(
          obs-output-strong-ref-link-support
          STATIC
          "${CMAKE_CURRENT_SOURCE_DIR}/output-strong-ref-link-support.c"
        )
        target_include_directories(
          obs-output-strong-ref-link-support
          PRIVATE "${CMAKE_SOURCE_DIR}" "${CMAKE_SOURCE_DIR}/libobs" "${CMAKE_BINARY_DIR}/config"
        )
        target_link_libraries(
          obs-output-strong-ref-link-support
          PRIVATE OBS::caption Uthash::Uthash "$<$<PLATFORM_ID:Windows>:OBS::w32-pthreads>"
        )
      endif()
      target_link_libraries(${_target} PRIVATE obs-output-strong-ref-link-support)
    endif()
  endforeach()
endfunction()
cmake_language(DEFER CALL _output_strong_ref_link_support)
