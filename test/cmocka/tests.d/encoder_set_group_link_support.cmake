# A Rust archive member can pull obs_encoder_set_group into any source-step
# test that links the archive. Give every such target the real private adapter,
# never a copy of the safe core.
function(_encoder_set_group_link_support)
  get_directory_property(_targets BUILDSYSTEM_TARGETS)
  foreach(_target IN LISTS _targets)
    if(NOT _target MATCHES "^test_")
      continue()
    endif()
    get_target_property(_links ${_target} LINK_LIBRARIES)
    if(NOT "libobs_rust-static" IN_LIST _links)
      continue()
    endif()
    get_target_property(_sources ${_target} SOURCES)
    set(_adapter "${CMAKE_CURRENT_SOURCE_DIR}/encoder-set-group-link-support.c")
    if(NOT _adapter IN_LIST _sources)
      target_sources(${_target} PRIVATE "${_adapter}")
      target_include_directories(${_target} PRIVATE "${CMAKE_SOURCE_DIR}" "${CMAKE_SOURCE_DIR}/libobs")
      target_link_libraries(
        ${_target}
        PRIVATE SIMDe::SIMDe Uthash::Uthash OBS::caption $<$<PLATFORM_ID:Windows>:OBS::w32-pthreads>
      )
    endif()
  endforeach()
endfunction()
cmake_language(DEFER CALL _encoder_set_group_link_support)
